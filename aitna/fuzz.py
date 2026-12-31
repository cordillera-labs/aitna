"""Typed random Aitna program generator — a fuzzer for realizer holes.

Generates SOURCE for random, sort-correct expressions (so most pass the checker)
across the FULL op surface: the SHELL-family pipe unaries (bevel/round/offset/
shell/thicken/double_sided), booleans, planar CSG, sweeps (every profile×rail),
extrude/revolve, loft, bridge, hull, section, weld, smoothmin, and stamp combinators
incl. mirror. The checker is the type oracle (we keep only VALID programs); the Blender
harness (`aitna.bpy.fuzz_build`) then BUILDS the valid ones and flags crashes / dropped
parts / degenerate output (non-finite/huge OR collapsed-to-a-line/point) — i.e.
checker↔realize divergences.

Two audits, two failure classes:
  - COVERAGE (`--coverage`): every op the checker accepts must appear in a VALID
    generated program — else the generator has drifted from the language (how the
    `shell` realizer hole hid).
  - SOUNDNESS (`--soundness`): the positive fuzzer only tests the REALIZER on valid
    programs, so it can't find a checker hole where an INVALID program is wrongly
    accepted and builds silently-wrong geometry — exactly the `box 0.5 0.4` scalar-
    corner gap. `generate_invalid` emits programs with one deliberate defect; the
    checker MUST reject each. Extend `_INVALID_GENS` as new arg-typing rules land.
  - RELATION SEAM (`--relations`): random relief source overlaps marks by chance
    but only in the INTERIOR of each footprint-relation class — a collinear edge or
    a crossing landing on a boundary sample are measure-zero under random floats,
    yet that seam is where `_fp_relation` (§3.9) bugs live (r34: a straddle whose
    crossing hit a perimeter sample was dropped as coincident). `relief_relation_
    audit` MANUFACTURES each boundary case (nested / straddle / crossing-on-sample /
    collinear-coincident / disjoint) with a known class, over randomized chart
    frames, and asserts the classifier. The adversarial-alignment counterpart to
    the random-middle build fuzz.

A fuzzer only finds holes in the constructs it EMITS, so a coverage audit guards
against the generator silently drifting from the language surface (this is exactly
how the `shell` realizer hole stayed invisible — the old generator never emitted
it). `coverage(n)` asserts every op in COVERAGE_OPS — anchored to the checker's own
`DISTRIBUTIVE_UNARY` — appears in ≥1 checker-VALID program; `--coverage` fails loudly
on any gap. (The audit also caught a latent fuzzer bug: the field-blend head is
`smoothmin`, not `smin`, so the old `smin` branch produced only checker-INVALID code
and never reached the realizer at all.)

Pure Python (no bpy): `generate(seed)` → (name, source). `valid_program(seed)`
retries until the checker is happy (or gives up). Run `python -m aitna.fuzz N` for a
validity-yield check, `--coverage N` for the op-coverage audit, `--soundness N` for the
checker-soundness audit, `--relations N` for the §3.9 relation-seam audit. All audits
also run in the test suite (test_eval).
"""
from __future__ import annotations
import random
import os
import re
from math import cos as _cos, sin as _sin
from .checker import check_text, DISTRIBUTIVE_UNARY
from . import fuzz_sorts as _sorts
from . import vocab as _vocab


def _postfreeze(src: str) -> str:
    """Bridge: every generator below builds SOURCE with the dense juxtaposed
    templates the pre-freeze grammar reads (`cyl radius:x height:y`, no parens) —
    rewriting each template to the post-freeze call syntax is a large, purely
    mechanical diff with no audit value. Re-emit through the post-freeze printer
    instead: parse with the legacy `aitna.parser` (still in-tree as the migration
    tool's reader — DECISIONS "The pre-freeze fallback is removed"), then print
    with `emit_postfreeze`, which is AST-identical. Every generator return funnels
    through here, so the surviving parser always reads its own dialect."""
    from .parser import parse as _parse_pre
    from grammar_freeze.emit_postfreeze import emit_program
    return emit_program(_parse_pre(src))


def _f(r, lo, hi, nd=2):
    return round(r.uniform(lo, hi), nd)


def _vec(r, lo=-0.4, hi=0.4):
    return f"({_f(r, lo, hi)}, {_f(r, lo, hi)}, {_f(r, lo, hi)})"


def _box_args(r):
    # min strictly below max on every axis
    a = [_f(r, -0.5, 0.0) for _ in range(3)]
    b = [_f(r, ai + 0.05, ai + 0.6) for ai in a]
    return f"({a[0]}, {a[1]}, {a[2]}) ({b[0]}, {b[1]}, {b[2]})"


def _bev(r, expr, p=0.3):
    """Sometimes wrap a solid in a cosmetic `bevel`/`round` — a transparent edge
    treatment that MUST leave structural introspection (a mount host's wall, the revolve
    flat-fold guard's flat prim) unchanged. Fuzzing the COMPOSITION (a bevel INTO a mount
    host / a revolve profile), not just bevel alone, is what surfaces a peel-blind match
    — exactly the `cylindrical on (cyl |> bevel)` drop that the bare-host generators
    couldn't reach."""
    if r.random() < p:
        return f"({expr}) |> {r.choice(['bevel', 'round'])} {_f(r, 0.02, 0.05)}"
    return expr


def _body_solid(r, p=0.4):
    """A combinator / joint / chain BODY: usually a prim, but ~p of the time a full
    COMPOSED solid (`_solid`). The stamp/mount/chain/joint machinery must be exercised
    over real compositions, not only bare prims — else `ring of { cyl ∖ box }`, a joint
    on a beveled boolean, a chain of composed segments are all UNREACHABLE by random
    sampling (the same hardcoded-slot dead-zone that hid `cylindrical on (cyl |> bevel)`,
    now at every combinator body). Depth kept low (1–2) so yield/size stay sane.

    ALWAYS parenthesized: a composed body can be a top-level boolean (`(a) ∩ (b)`), and
    `|>` binds TIGHTER than `∩` — so a caller that appends a pipe (`{body} |> move`, the
    mirror stamp / structured-part `sep`) would mis-scope `a ∩ b |> move` to `a ∩ (b |>
    move)`, moving one operand out of overlap → an empty/wrong build. Wrapping makes the
    body a single unit at every seam (a prim in parens is harmless)."""
    body = _solid(r, r.randint(1, 2)) if r.random() < p else _solid_prim(r)
    return f"({body})"


def _decorate_host(r, base, p=0.5):
    """Compose CHART-PRESERVING wrappers onto a mount-host solid — `bevel`/`round` (edge
    treatment), `move`/uniform `scale` (transforms the chart co-varies with via _peel_xf).
    NOT booleans/hull/shell (would change or destroy the wall the chart reads) — those
    stay out so the host remains chartable while the fuzzer still reaches
    `cylindrical on (cyl |> bevel |> move …)`-style host compositions."""
    expr, n = base, 0
    while r.random() < p and n < 2:
        op = r.choice([f"bevel {_f(r, 0.02, 0.05)}", f"round {_f(r, 0.02, 0.05)}",
                       f"move {_vec(r, -0.25, 0.25)}", f"scale {_f(r, 0.8, 1.3)}"])
        expr = f"({expr}) |> {op}"
        n += 1
    return expr


# ---- generators by RESULT SORT --------------------------------------------- #
def _solid_prim(r):
    return r.choice([
        lambda: f"box {_box_args(r)}",
        lambda: f"cyl {_f(r, 0.1, 0.5)} {_f(r, 0.2, 0.8)}",
        lambda: f"cone {_f(r, 0.1, 0.4)} {_f(r, 0.0, 0.3)} {_f(r, 0.2, 0.8)}",
        lambda: f"sphere {_f(r, 0.1, 0.5)}",
        lambda: f"prism {r.randint(3, 8)} {_f(r, 0.1, 0.5)} {_f(r, 0.2, 0.7)}",
    ])()


def _planar_surface(r):
    return r.choice([
        lambda: f"disc {_f(r, 0.1, 0.5)}",
        lambda: f"quad {_f(r, 0.2, 0.8)} {_f(r, 0.2, 0.8)}",
        lambda: f"ngon {r.randint(3, 8)} {_f(r, 0.1, 0.5)}",
        lambda: f"annulus {_f(r, 0.05, 0.15)} {_f(r, 0.2, 0.45)}",
        lambda: f"sector {_f(r, 0.2, 0.5)} 0 {_f(r, 1.0, 5.0)}",
        lambda: _polygon(r),
    ])()


def _filled_prof(r):
    """A SIMPLY-CONNECTED filled profile (disc/quad/ngon) — sweeps/lofts to a clean
    solid that charts (`@ center`) and bevels. Excludes `annulus` (holed) and `sector`
    (centre in the void): both are valid filled regions but NOT simply-connected, so a
    swept/lofted one has no single chart (`_planar_surface` keeps them for extrude/revolve,
    where a washer/wedge is the point)."""
    return r.choice([
        lambda: f"disc {_f(r, 0.1, 0.5)}",
        lambda: f"quad {_f(r, 0.2, 0.8)} {_f(r, 0.2, 0.8)}",
        lambda: f"ngon {r.randint(3, 8)} {_f(r, 0.1, 0.5)}",
    ])()


def _polygon(r):
    # a convex flat polygon: 3-5 points sampled at ascending angles, z = 0
    # (nonzero z would trip E-POLYGON-FLAT and refuse the program — polygon is
    # deliberately planar)
    n = r.randint(3, 5)
    base = r.uniform(0, 6.28)
    pts = []
    for i in range(n):
        th = base + 6.283 * i / n + r.uniform(0, 3.0 / n)
        rad = _f(r, 0.15, 0.45)
        pts.append(f"({round(rad * _cos(th), 2)}, {round(rad * _sin(th), 2)}, 0)")
    return f"polygon [{', '.join(pts)}]"


def _closed_path(r):
    return r.choice([
        lambda: f"circle {_f(r, 0.1, 0.5)}",
        lambda: f"rect {_f(r, 0.2, 0.7)} {_f(r, 0.2, 0.7)}",
    ])()


def _open_path(r):
    n = r.randint(2, 5)
    pts = ", ".join(_vec(r, -0.6, 0.6) for _ in range(n))
    head = r.choice(["polyline", "catmull"])
    return f"{head} [{pts}]"


def _rail(r):
    return r.choice([
        _open_path,
        lambda r: f"arc (0,0,0) {_f(r, 0.2, 0.6)} 0 {_f(r, 1.0, 6.0)}",
        lambda r: f"circle {_f(r, 0.2, 0.5)}",
        lambda r: (f"elbow from:(0,0,0) via:({_f(r, 0.2, 0.4)},0,{_f(r, 0.1, 0.3)}) "
                   f"to:({_f(r, 0.4, 0.7)},0,{_f(r, 0.3, 0.5)})"),
    ])(r)


def _extract(r):
    """Pull one native face off a solid and give it thickness — exercises `faces` +
    the normal selector + thicken. Cube/cyl/box have well-formed faces (a sphere's
    are slivers). Selected by MEANING since subscripting left the language
    (DECISIONS.md 2026-08-12); a cardinal normal survives the optional bevel, which
    rounds the edges and leaves the face centres."""
    solid = r.choice([f"cube {_f(r, 0.5, 1.0)}", f"cyl {_f(r, 0.3, 0.5)} {_f(r, 0.4, 0.8)}",
                      f"box {_box_args(r)}"])
    solid = _bev(r, solid, p=0.3)     # a beveled host still has addressable faces
    nrm = r.choice(["(0,0,1)", "(0,0,-1)", "(1,0,0)", "(0,1,0)"])
    return f"(faces ({solid}) normal:{nrm}) |> thicken {_f(r, 0.02, 0.05)}"


def _scatter(r):
    """Structured random arrangement of an element (or kit) on a cube face: jittered,
    density-culled, flush-oriented — the real operator behind 'greebling'."""
    face = f"planar on (cube 1.3) normal:{r.choice(['(0,0,1)', '(1,0,0)', '(0,1,0)'])}"
    knobs = (f"count:{r.randint(6, 16)} density:{_f(r, 0.5, 1.0)} seed:{r.randint(0, 20)} "
             f"dist:{r.choice(['jittered', 'poisson', 'voronoi'])}")
    if r.random() < 0.5:
        return (f"scatter on ({face}) of {{ cube {_f(r, 0.08, 0.16)} }} {knobs} "
                f"yaw:{r.choice(['quarter', 'free'])}")
    parts = [r.choice([f"cube {_f(r, 0.08, 0.16)}", f"cyl {_f(r, 0.05, 0.1)} {_f(r, 0.1, 0.25)}",
                       f"sphere {_f(r, 0.05, 0.1)}"]) for _ in range(r.randint(2, 3))]
    return f"scatter on ({face}) of [{', '.join(parts)}] {knobs} scale:({_f(r, 0.6, 0.8)}, {_f(r, 1.0, 1.3)})"


def _fracture(r):
    """The destructive 3-D sibling of `panel`: split one solid into fragment shards.
    dist:grid dices the bbox (nx×ny×nz blocks); dist:voronoi/poisson carve organic
    shards from `count` seeds. `gap` is the crack kerf. Whole-solid, no `on` host."""
    if r.random() < 0.5:
        op = (f"fracture dist:grid nx:{r.randint(2, 4)} ny:{r.randint(1, 3)} "
              f"nz:{r.randint(1, 3)} gap:{_f(r, 0.01, 0.04)}")
    else:
        op = (f"fracture dist:{r.choice(['voronoi', 'poisson'])} "
              f"count:{r.randint(6, 16)} gap:{_f(r, 0.01, 0.04)} seed:{r.randint(0, 20)}")
    return f"({_solid_prim(r)}) |> {op}"


def _edges_expr(r):
    """Edge geometry (`edges`/`∂`) used as a sweep RAIL or a selective bevel/round
    SELECTOR. Same solid literal on both sides of a selective bevel so the exact-position
    match resolves (checker requires a solid edge; the realizer matches by coords)."""
    solid = r.choice(["cube 1", "cube (1,0.6,0.8)", "prism 6 0.5 0.8"])
    nrm = r.choice(["(0,0,1)", "(1,0,0)", "(0,1,0)"])
    dirn = r.choice(["(0,0,1)", "(1,0,0)", "(0,1,0)"])
    ev = r.choice([
        f"edges ({solid}) direction:{dirn}",
        f"edges ({solid}) normal:{nrm}",
        f"∂ (planar on ({solid}) normal:{nrm})",
    ])
    if r.random() < 0.5:
        return f"sweep (disc {_f(r, 0.02, 0.06)}) along ({ev})"
    op, w = r.choice(['bevel', 'round']), _f(r, 0.02, 0.07)
    # Its own stream, so the programs of the other generators keep their seeds.
    q = random.Random(f"{solid}{ev}{op}{w}")
    if q.random() < 0.4:
        # a part of ONE edge, `edge @ lo..hi`: only an open edge has a start
        solid = f"cube ({_f(q, 0.3, 0.9)}, {_f(q, 0.3, 0.9)}, {_f(q, 0.3, 0.9)})"
        n1, n2 = q.choice([("(0,0,1)", "(0,-1,0)"), ("(1,0,0)", "(0,1,0)"), ("(0,0,-1)", "(-1,0,0)")])
        lo = q.choice([0.0, _f(q, 0.05, 0.4)])
        hi = q.choice([1.0, _f(q, 0.6, 0.95)])
        ev = (f"((∂ (planar on ({solid}) normal:{n1})) ∩ (∂ (planar on ({solid}) normal:{n2})))"
              f" @ {lo}..{hi}")
    # a `bevel` takes a count of flat faces, and a `round` is an arc that takes none
    n = f" segments:{q.randint(2, 5)}" if op == "bevel" and q.random() < 0.5 else ""
    return f"({solid}) |> {op} ({ev}) radius:{w}{n}"


def _detail(r):
    """A detail op (panel/inset) on a cardinal face of a cube. `panel` tiles the face with
    raised panels — dist:grid (rects) or dist:voronoi/poisson (organic cells); `inset` is a
    framed panel. All additive box/prism composites on the face (cube has all cardinals)."""
    sel = f"planar normal:{r.choice(['(0,0,1)', '(1,0,0)', '(0,1,0)'])}"
    op = r.choice([
        f"panel on ({sel}) rows:{r.randint(2, 4)} cols:{r.randint(2, 4)} gap:{_f(r, 0.03, 0.08)}",
        (f"panel on ({sel}) dist:{r.choice(['voronoi', 'poisson'])} "
         f"count:{r.randint(8, 20)} gap:{_f(r, 0.02, 0.05)} seed:{r.randint(0, 20)}"),
        f"inset on ({sel}) size:({_f(r, 0.4, 0.7)}, {_f(r, 0.4, 0.7)})",
    ])
    return f"(cube 1) |> {op}"


def _facing(r):
    """A `facing:inward|outward` selector arg — only ever attached to a HOLLOW host (an inner
    bore wall is real material there), so every emit stays sound (facing:inward on a solid host
    E-CAPs). Half the time picks the inner wall, sometimes the (default) outer explicitly."""
    return f" facing:{r.choice(['inward', 'outward'])}" if r.random() < 0.6 else ""


def _hollow_cyl(r):
    """A HOLLOW cylinder wall — an `annulus`-extruded band or a `|> shell`ed cyl/prism — plus an
    optional `facing:` (inner bore vs outer wall). Metric (a cylinder wall); a real inner wall."""
    ri = _f(r, 0.25, 0.4)
    ro = round(ri + _f(r, 0.12, 0.22), 3)
    hollow = r.choice([
        f"(annulus {ri} {ro}) |> extrude {_f(r, 0.6, 1.1)}",
        f"cyl {ro} {_f(r, 0.8, 1.2)} |> shell {_f(r, 0.05, 0.09)}",
        f"prism {r.randint(6, 8)} {ro} {_f(r, 0.8, 1.2)} |> shell {_f(r, 0.05, 0.09)}",
    ])
    return f"cylindrical on ({hollow}){_facing(r)}"


def _hollow_tube(r):
    """A HOLLOW swept-tube wall — an `annulus` swept along a closed rail (a hollow torus) — plus
    an optional `facing:` (the cross-section bore vs the outer wall). Curved (spread-only)."""
    ri = _f(r, 0.1, 0.16)
    ro = round(ri + _f(r, 0.08, 0.14), 3)
    return f"tubular on (sweep (annulus {ri} {ro}) along (circle {_f(r, 0.5, 0.8)})){_facing(r)}"


def _revolve_shell(r):
    """A `revolve` SHELL (a lathe / vase wall) — a DIRECT curved surface (no selector); its
    `facing:` rides the mount combinator, handled by `_surf_mount`. A monotone open meridian."""
    n = r.randint(3, 5)
    pts = ", ".join(f"({_f(r, 0.35, 0.7)}, 0, {round(0.32 * i, 2)})" for i in range(n))
    return f"revolve (polyline [{pts}]) tau"


def _metric_surface(r):
    """A metric-rectangular charted surface (§3.8): a flat prim, a solid's cardinal face, a
    cylinder wall, or a HOLLOW cylinder band/shell (with optional `facing:`). `gap`/`offset`
    (metric pitch) AND `spread` (normalized) both mount."""
    return r.choice([
        lambda: f"quad {_f(r, 1.0, 1.6)} {_f(r, 1.0, 1.6)}",
        lambda: f"disc {_f(r, 0.5, 0.9)}",
        lambda: f"ngon {r.randint(4, 8)} {_f(r, 0.5, 0.9)}",
        lambda: f"planar on ({_decorate_host(r, f'cube {_f(r, 1.0, 1.5)}')}) normal:{r.choice(['(0,0,1)', '(1,0,0)', '(0,1,0)'])}",
        lambda: f"cylindrical on ({_decorate_host(r, f'cyl {_f(r, 0.4, 0.6)} {_f(r, 0.8, 1.2)}')})",
        lambda: _hollow_cyl(r),
        lambda: _hollow_cyl(r),                       # weight the hollow-host + facing cases
    ])()


def _curved_surface(r):
    """A doubly/variably-curved charted surface: sphere/cone/tubular faces, incl. a HOLLOW
    swept tube (with optional `facing:`). `spread`-ONLY (a metric `gap`/`offset` E-CAPs —
    circumference/curvature varies), but `@`-seating a single frame works."""
    return r.choice([
        # a sphere is a FIELD solid — no edges to `bevel` (that E-CAPs), so it hosts bare
        lambda: f"spherical on (sphere {_f(r, 0.5, 0.8)})",
        lambda: f"conical on ({_bev(r, f'cone {_f(r, 0.4, 0.6)} {_f(r, 0.1, 0.25)} {_f(r, 0.8, 1.1)}')})",
        lambda: f"tubular on (sweep (disc {_f(r, 0.08, 0.12)}) along (circle {_f(r, 0.5, 0.7)}))",
        lambda: _hollow_tube(r),
    ])()


def _mount_elem(r):
    """A small element (or a `move`d box) to seat/bank on a surface — sometimes bevelled/
    rounded so the mounted-body composition is exercised (kept SMALL so it doesn't overrun
    the face into coincident-face soup; the free-standing `_stamp` bodies take the fuller
    `_body_solid` composition)."""
    # a `sphere` is a FIELD solid (no sharp edges) — `bevel`/`round` E-CAP on it, so it
    # stays un-bevelled; only the edged bases (cyl/box) take the mounted-body bevel.
    if r.random() < 0.33:
        return f"sphere {_f(r, 0.04, 0.07)}"
    base = r.choice([f"cyl {_f(r, 0.03, 0.06)} {_f(r, 0.08, 0.16)}", f"box {_box_args(r)}"])
    return _bev(r, base, p=0.35)


def _mount_layout(r, curved, small=False):
    """A frame-combinator STAMP to lay ON a surface (no `on` clause yet). `radial`/`ring`
    are RADIUS-spaced (a ring on the face — valid on ANY chart incl. curved, and `gap`/
    `spread` on them is E-ARG); `grid`/`linear` take a metric pitch (`gap`/`offset`) ONLY on
    a metric-rectangular surface, else a normalized `spread` — scalar (fixed fraction) or an
    `a..b` RATIO-range (fill that band; parenthesized, and NOT combined with `at:` since the
    band is already absolute). `at:` (kept near centre) re-anchors the block; `start:` phases
    a ring. Radii/spreads stay CONSERVATIVE + centred (tighter on a curved or sub-patch chart,
    whose metric extent is smaller) so frames land on the face — an off-face frame is a
    non-fatal W-LAYOUT note, but a clean fuzz keeps them out so real drops stand out. Kept
    SOUND (metric pitch never on a curved surface) so every emit is checker-valid."""
    at = f" at:({_f(r, 0.42, 0.58)}, {_f(r, 0.42, 0.58)})" if r.random() < 0.3 else ""
    if r.random() < 0.4:                              # radial / ring — radius-spaced (any surf)
        head = r.choice(["radial", "ring"])
        start = f" start:{_f(r, 0.0, 3.0)}" if r.random() < 0.5 else ""
        rad = _f(r, 0.07, 0.14) if (curved or small) else _f(r, 0.14, 0.26)
        return f"{head} count:{r.randint(4, 8)} radius:{rad}{start}{at}"
    if not curved and r.random() < 0.5:               # metric pitch — metric surfaces only
        return r.choice([f"grid rows:2 cols:2 gap:(0.1,0.1){at}",
                         f"linear count:3 offset:(0.1,0,0){at}"])
    if r.random() < 0.5:                              # normalized scalar spread (any surf)
        return r.choice([f"grid rows:2 cols:2 spread:(0.25,0.25){at}",
                         f"linear count:3 spread:0.25{at}"])
    lo, hi = _f(r, 0.2, 0.35), _f(r, 0.6, 0.8)        # parenthesized ratio-RANGE (fill a band)
    return r.choice([f"grid rows:2 cols:2 spread:({lo}..{hi}, {lo}..{hi})",
                     f"linear count:3 spread:({lo}..{hi})"])


def _surf_mount(r):
    """Surface `@`/`on` mounting (§3.8 keystone + the full mount-keyword surface) — the
    operators the flat fuzzer never emitted. Builds a charted surface (flat / cardinal-face /
    cylinder-wall / curved), optionally a named SIDE (`.front/.back`, `.back` flips n̂) and/or
    a rescaled SUB-PATCH (`@ (a..b,c..d)`), then either SEATS one part at a chart point
    (`surf @ (u,v)` |> move) or mounts a radial/ring/grid/linear layout on it (`… on S of {…}`).
    Pitch↔surface is kept SOUND (metric `gap`/`offset` only on metric-rectangular surfaces) so
    every emit is checker-valid; the metric-on-curved divergence is guarded by the soundness
    audit (`_bad_metric_mount`) instead. A realize drop here is a chart↔`@`/`on` divergence."""
    if r.random() < 0.15:                             # a `revolve` SHELL — a DIRECT surface whose
        surf = _revolve_shell(r)                      # `facing:` rides the mount COMBINATOR
        fc = f" facing:{r.choice(['inward', 'outward'])}" if r.random() < 0.5 else ""
        # a spread bank (never radial: a revolve's varying extent + radial radius overruns);
        # no sub-patch either — the compounding tips frames off the lathe wall (W-LAYOUT noise).
        lo, hi = _f(r, 0.25, 0.35), _f(r, 0.6, 0.75)
        lay = r.choice([f"grid rows:2 cols:2 spread:(0.25,0.25)",
                        f"grid rows:2 cols:2 spread:({lo}..{hi}, {lo}..{hi})",
                        f"linear count:3 spread:0.25"])
        return f"{lay}{fc} on ({surf}) of {{ {_mount_elem(r)} }}"
    curved = r.random() < 0.45
    surf = _curved_surface(r) if curved else _metric_surface(r)
    # a named SIDE (.back flips n̂) — but not on a host that already picked a wall via `facing:`
    if "facing:" not in surf and r.random() < 0.4:
        surf = f"({surf}).{r.choice(['front', 'back'])}"
    small = r.random() < 0.35
    if small:                                         # restrict to a hole-free sub-patch
        a, b = _f(r, 0.1, 0.3), _f(r, 0.7, 0.9)
        surf = f"({surf}) @ ({a}..{b}, {a}..{b})"
    if r.random() < 0.35:                             # SEAT one part: `move` (translate) OR `align`
        u, v = _f(r, 0.25, 0.75), _f(r, 0.25, 0.75)   # (orient the part's +Z to the chart normal)
        return f"({_mount_elem(r)}) |> {r.choice(['move', 'align'])} (({surf}) @ ({u}, {v}))"
    return f"{_mount_layout(r, curved, small)} on ({surf}) of {{ {_mount_elem(r)} }}"


# Solid→Solid pipe unaries (sort-preserving): the SHELL-family ops the old fuzzer
# never emitted. `bevel`/`round`/`offset`/`shell` all take one number on a solid.
def _edged_prim(r):
    """A hard-surface prim that carries sharp bevelable EDGES — every core solid
    except `sphere` (a field solid with no edges: `bevel`/`round` E-CAP on it)."""
    return r.choice([
        lambda: f"box {_box_args(r)}",
        lambda: f"cyl {_f(r, 0.1, 0.5)} {_f(r, 0.2, 0.8)}",
        lambda: f"cone {_f(r, 0.1, 0.4)} {_f(r, 0.0, 0.3)} {_f(r, 0.2, 0.8)}",
        lambda: f"prism {r.randint(3, 8)} {_f(r, 0.1, 0.5)} {_f(r, 0.2, 0.7)}",
    ])()


def _edged_solid(r, depth):
    """A hard-surface solid GUARANTEED to carry bevelable edges — the valid inner
    for `bevel`/`round`. Excludes FIELD solids (`sphere`/`smoothmin`) and smooth
    swept tubes (`sweep … along`), none of which have sharp edges to fillet; keeps
    edged compositions (booleans / hull / extrude / loft of filled profiles)."""
    if depth <= 0 or r.random() < 0.45:
        return _edged_prim(r)
    k = r.random()
    if k < 0.4:
        return (f"({_edged_solid(r, depth - 1)}) {r.choice(['∪', '∩', '∖'])} "
                f"({_edged_prim(r)})")
    if k < 0.65:
        n = r.randint(2, 3)
        return f"hull (group [{', '.join(_edged_prim(r) for _ in range(n))}])"
    if k < 0.85:
        return f"({_filled_prof(r)}) |> extrude {_f(r, 0.1, 0.6)}"
    return (f"loft ({_filled_prof(r)}) "
            f"(({_filled_prof(r)}) |> move (0,0,{_f(r, 0.3, 0.7)}))")


def _solid_unary(r, depth):
    # `bevel`/`round` need SHARP EDGES (a field solid / swept tube / surface has none
    # → E-CAP), so they wrap an edged solid; `offset`/`shell` are representation-general
    # (any solid, field included), so they wrap the full `_solid`.
    if r.random() < 0.5:
        op = r.choice([f"bevel {_f(r, 0.01, 0.06)}", f"round {_f(r, 0.01, 0.06)}"])
        inner = _edged_solid(r, depth)
    else:
        op = r.choice([f"offset {_f(r, -0.04, 0.08)}", f"shell {_f(r, 0.02, 0.08)}"])
        inner = _solid(r, depth)
    return f"({inner}) |> {op}"


def _xf(r, inner):
    op = r.choice([
        f"move {_vec(r)}",
        f"rotx {_f(r, 0, 6.2)}", f"roty {_f(r, 0, 6.2)}", f"rotz {_f(r, 0, 6.2)}",
        f"scale {_f(r, 0.5, 1.8)}",
    ])
    return f"({inner}) |> {op}"


def _solid(r, depth):
    if depth <= 0:
        return _solid_prim(r)
    k = r.random()
    if k < 0.24:
        return _solid_prim(r)
    if k < 0.36:
        return _xf(r, _solid(r, depth - 1))
    if k < 0.46:                                  # SHELL-family unary on a solid
        return _solid_unary(r, depth - 1)
    if k < 0.58:                                  # boolean of two solids
        if r.random() < 0.22:                     # halfspace crop/cap — ONLY under ∩/∖
            op = r.choice(["∩", "∖"])             # (∪ would union in a world-size slab)
            nrm = r.choice(["(0,0,1)", "(0,0,-1)", "(1,0,0)", "(0,1,0)",
                            f"({_f(r, -1, 1)}, {_f(r, -1, 1)}, 1)"])
            return (f"({_solid(r, depth - 1)}) {op} "
                    f"(halfspace (plane normal:{nrm} at:{_vec(r, -0.1, 0.1)}))")
        op = r.choice(["∪", "∩", "∖"])
        return f"({_solid(r, depth - 1)}) {op} ({_solid(r, depth - 1)})"
    if k < 0.66:                                  # extrude a planar surface
        return f"({_planar_surface(r)}) |> extrude {_f(r, 0.1, 0.6)}"
    if k < 0.72:                                  # thicken a planar surface → slab
        return f"({_planar_surface(r)}) |> thicken {_f(r, 0.02, 0.12)}"
    if k < 0.78:                                  # revolve a planar surface — but NOT an
        # axis-straddling profile (annulus/sector at origin): those realize to over-
        # manifold self-intersecting solids (annulus tau-revolve: 4608/4608 edges >2
        # faces), and an exact boolean against that soup can HANG Blender for tens of
        # minutes (found via seed 28's `(annulus|>revolve 3.43) ∖ (quad|>extrude)`,
        # which swap-stormed an 11GB box). See the gap ledger below.
        prof = r.choice([
            lambda: f"disc {_f(r, 0.1, 0.5)}",
            lambda: f"quad {_f(r, 0.2, 0.8)} {_f(r, 0.2, 0.8)}",
            lambda: f"ngon {r.randint(3, 8)} {_f(r, 0.1, 0.5)}",
        ])()
        # sometimes bevel the flat profile — exercises the flat-fold guard's peel (a
        # beveled disc/quad must still be recognized as the degenerate on-axis case).
        # Kept to the SAFE profiles here (annulus/sector stay excluded — the hang).
        return f"({_bev(r, prof)}) |> revolve {_f(r, 1.0, 6.2)}"
    if k < 0.86:                                  # sweep a FILLED profile → solid tube
        # (a Path profile — circle/rect — sweeps to a SURFACE by dimension-by-sort, so it
        # would mix-sort under a later boolean/shell; keep `_solid` genuinely solid.)
        prof, rail = _filled_prof(r), _rail(r)
        # a constant law is legal on each rail, also on a closed one (no draw from `r`)
        law = ["", " twist:0.4", " scale:0.9", " scale:(0.9,0.7) twist:0.4"][len(prof + rail) % 4]
        return f"sweep ({prof}){law} along ({rail})"
    if k < 0.89:                                  # loft two FILLED profiles (z-offset) → solid
        return (f"loft ({_filled_prof(r)}) "
                f"(({_filled_prof(r)}) |> move (0,0,{_f(r, 0.3, 0.7)}))")
    if k < 0.93:                                  # hull a group of prims → convex solid
        n = r.randint(2, 3)
        return f"hull (group [{', '.join(_solid_prim(r) for _ in range(n))}])"
    if k < 0.955:                                 # weld a group of solids (band ≥2% —
        n = r.randint(2, 3)                       # a 1% band is a coin flip per 400 seeds
        items = ", ".join(_solid(r, 0) for _ in range(n))
        return f"weld (group [{items}])"
    if k < 0.97:                                  # bridge two solids (zero-DOF auto-face
        # loft between nearest usable faces) — separate them so the caps differ.
        return (f"bridge ({_solid_prim(r)}) "
                f"(({_solid_prim(r)}) |> move {_vec(r, 0.6, 1.2)})")
    # field blend — the head is `smoothmin(a, b, k:)`, NOT `smin` (the old fuzzer used
    # `smin`, which the checker rejects E-NAME, so it never reached a valid program —
    # a fuzzer bug the coverage audit caught). Needs Field solids; prims qualify.
    return f"smoothmin(({_solid_prim(r)}), ({_solid_prim(r)}), k:{_f(r, 0.05, 0.2)})"


def _surface(r, depth):
    k = r.random()
    if depth > 0 and k < 0.34:                    # planar CSG (coplanar)
        op = r.choice(["∪", "∩", "∖"])
        return f"({_planar_surface(r)}) {op} ({_planar_surface(r)})"
    if k < 0.50:                                  # open-profile ribbon
        return f"sweep ({_open_path(r)}) along ({_rail(r)})"
    if k < 0.62:                                  # double_sided (Surface→Surface, RIG-preserving)
        tag = r.randint(0, 999999)
        return f"({_planar_surface(r)}) |> double_sided front:fa{tag} back:fb{tag}"
    if k < 0.72:                                  # offset a planar surface (2-D contour)
        return f"({_planar_surface(r)}) |> offset {_f(r, -0.03, 0.06)}"
    if k < 0.74:                                  # section a solid by a plane → Surface
        return f"section ({_solid_prim(r)}) (plane normal:{_vec(r, -1, 1)})"
    if k < 0.80:                                  # fill a closed path → the region it bounds
        return f"fill ({_closed_path(r)})"
    if k < 0.90:                                  # a loft THROUGH a stack of profiles
        n = r.randint(3, 4)
        rungs = ", ".join(f"circle {_f(r, 0.15, 0.5)} |> move (0,0,{round(0.4 * i, 2)})"
                          for i in range(n))
        return f"loft [{rungs}]"
    return _planar_surface(r)


def _stamp(r):
    body = _body_solid(r)
    return r.choice([
        f"ring count:{r.randint(3, 8)} radius:{_f(r, 0.4, 1.2)} of {{ {body} }}",
        f"radial count:{r.randint(3, 8)} radius:{_f(r, 0.4, 1.2)} of {{ {body} }}",
        f"linear count:{r.randint(2, 6)} offset:{_vec(r, 0.2, 0.6)} of {{ {body} }}",
        f"linear count:{r.randint(2, 6)} along ({_rail(r)}) roll:{_f(r, 0, 3)} of {{ {body} }}",
        f"grid rows:{r.randint(2, 4)} cols:{r.randint(2, 4)} gap:{_vec(r, 0.3, 0.6)} of {{ {body} }}",
        f"mirror axis:{r.choice(['x', 'y', 'z'])} of {{ {body} |> move {_vec(r, 0.2, 0.5)} }}",
        # place a body at each frame of a bare layout combinator (a FrameSet)
        f"place (ring count:{r.randint(3, 8)} radius:{_f(r, 0.4, 1.0)}) of {{ {body} }}",
    ])


def _map_element(r):
    """Element-wise functional map: closure gets each VALUE. Over a solid's faces
    (panel every face) or a group of solids (transform each)."""
    if r.random() < 0.5:
        return (f"map (faces (cube {_f(r, 0.6, 1.2)})) "
                f"of {{ f: Surface -> f |> thicken {_f(r, 0.02, 0.06)} }}")
    n = r.randint(2, 3)
    items = ", ".join(_body_solid(r, p=0.3) for _ in range(n))
    return f"map (group [{items}]) of {{ s -> s |> move {_vec(r, 0.3, 0.8)} }}"


def _part_expr(r):
    k = r.random()
    if k < 0.46:
        return _solid(r, r.randint(1, 3))
    if k < 0.66:
        return _surface(r, r.randint(0, 2))
    if k < 0.80:
        return _stamp(r)
    if k < 0.86:
        return _extract(r)                        # faces(solid)[k] |> thicken
    if k < 0.88:
        return _detail(r)                         # panel/inset on a face (sugar)
    if k < 0.92:
        return _scatter(r)                        # structured random arrangement
    if k < 0.945:
        return _fracture(r)                       # destructive split into shards
    if k < 0.965:                                 # (band ≥2% — a 1% band is a coin
        return _edges_expr(r)                     # flip per 400 coverage seeds)
    if k < 0.98:
        return _surf_mount(r)                     # `surf @ (u,v)` seat / sub-patch mount
    return _map_element(r)                        # map over faces/group (functional)


def _rgb(r):
    return f"({_f(r, 0.2, 0.9)}, {_f(r, 0.2, 0.9)}, {_f(r, 0.2, 0.9)})"


def generate_structured(seed: int):
    """A shape exercising the APPEARANCE / RIG / ANIMATION / MOUNTING surface the flat
    generator never touched — with referential integrity (a finish targets a real part,
    a joint a real anchor, an attach two distinct free parts). Each block is a
    confirmed-valid template; blocks are emitted in dependency order (params → lets →
    anchors → parts → joints → finishes → attach → animate) so the whole shape checks."""
    r = random.Random(seed)
    name = f"fuzz{seed}"
    u = seed % 997                                    # unique suffix base for this shape
    params, lets, anchors, parts, joints, finishes, attaches, animates = ([] for _ in range(8))

    npart = r.randint(2, 4)
    pnames = [f"p{i}" for i in range(npart)]
    for i, pn in enumerate(pnames):
        sep = f" |> move {_vec(r, 0.5, 1.1)}" if i else ""
        # p0 (jointed/attached below) and the rest may be COMPOSED solids, not just prims,
        # so joints/attach/finishes are exercised over real compositions (a hinge on a
        # beveled boolean, a finish on a welded part) — not only bare prims.
        parts.append(f"  part {pn} = {_body_solid(r, p=0.35)}{sep}")
    used = set()                                      # parts consumed by a joint (no reuse)

    if r.random() < 0.6:                              # material (+ maybe texture) + finish
        m = f"mat{u}"
        if r.random() < 0.4:
            t = f"tex{u}"
            pat = r.choice(["checker", "grid", "noise", "dots"])
            lets.append(f"  let {t}: Texture = texture pattern:{pat} scale:{r.randint(3, 8)}")
            lets.append(f"  let {m}: Material = material base_colour:{t} roughness:{_f(r, 0.2, 0.8)}")
        else:
            lets.append(f"  let {m}: Material = material base_colour:{_rgb(r)} "
                        f"roughness:{_f(r, 0.2, 0.8)} metallic:{_f(r, 0.0, 1.0)}")
        # what fills the part. It takes no number of the stream, so no other program changes
        under = f" inside:{m}" if seed % 3 == 0 else ""
        own = random.Random(f"{m}{len(pnames)}{lets[-1]}")     # keeps the draws below as they are
        if len(pnames) > 1 and own.random() < 0.5:      # a list of parts, and of materials
            some = own.sample(pnames, own.randint(1, min(len(pnames), 4)))
            if own.random() < 0.6:
                lets.append(f"  let {m}b: Material = material base_colour:{_rgb(own)}")
                m = f"[{', '.join(own.choices([m, m + 'b'], k=own.randint(1, 3)))}]"
                under = under and f" inside:{m}"
            finishes.append(f"  finish [{', '.join(some)}] with:{m}{under}")
        else:
            finishes.append(f"  finish {r.choice(pnames)} with:{m}{under}")
    if seed % 7 == 0:                                 # the pieces of a part; no number of the stream
        finishes.append(f"  break {pnames[seed % npart]} with:(fracture count:{2 + seed % 5})")

    if r.random() < 0.5:                              # transform-channel animation
        sp = f"spin{u}"
        params.append(f"  param {sp}: angle in 0..tau = 0")
        parts.append(f"  part anim{u} = {_solid_prim(r)} |> "
                     f"{r.choice(['rotx', 'roty', 'rotz'])} {sp} |> move {_vec(r, 0.5, 1.1)}")
        animates.append(f"  animate {sp} loop period:{_f(r, 1.0, 4.0)} "
                        f"ease:{r.choice(['linear', 'sine.inOut'])}")

    jointed_part = None                               # the moving part, if any
    if r.random() < 0.55:                             # a joint on a part (+ maybe animate)
        pj = pnames[0]; used.add(pj); jointed_part = pj
        jkind = r.choice(["hinge", "slide", "travel"])
        if jkind == "travel":                         # rides a closed Path
            lets.append(f"  let jpath{u}: Path = circle {_f(r, 0.3, 0.6)}")
            joints.append(f"  joint jt{u} = travel {pj} to:jpath{u} -> "
                          f"dof{u}: ratio in 0..1 = 0")
        elif jkind == "hinge":                        # rotates ABOUT an Axis (D7)
            anchors.append(f"  anchor ax{u} = axis (segment (-0.1,0,0) (0.1,0,0))")
            joints.append(f"  joint jt{u} = hinge {pj} to:ax{u} -> dof{u}: angle in -1..1 = 0")
        else:                                         # slide moves ALONG a Path rail (D7)
            anchors.append(f"  anchor ax{u} = segment (-0.1,0,0) (0.1,0,0)")
            joints.append(f"  joint jt{u} = slide {pj} to:ax{u} -> dof{u}: ratio in 0..1 = 0")
        if r.random() < 0.6:
            animates.append(f"  animate dof{u} loop period:{_f(r, 1.0, 3.0)} ease:sine.inOut")
        # ~half of jointed shapes STACK a second joint riding the first (a
        # multi-DOF chain on a moving parent — hinge on hinge/slide/TRAVEL,
        # the gantry-rider class the moving-parent composition law covers):
        # the child's subtree must transport with the carriage, whatever the
        # parent kind.
        rest = [p for p in pnames if p not in used]
        if rest and r.random() < 0.5:
            pk = rest[0]; used.add(pk)
            anchors.append(f"  anchor axs{u} = axis (segment (0,-0.1,0.2) (0,0.1,0.2))")
            joints.append(f"  joint js{u} = hinge {pk} on jt{u} to:axs{u} -> "
                          f"dofs{u}: angle in -1..1 = 0")

    free = [p for p in pnames if p not in used]       # attach a part rigidly onto a FRAME
    if jointed_part and free and r.random() < 0.35:    # CARRIED: attach onto the moving
        a = free.pop(0)                                # part — the rig must carry the
        attaches.append(f"  attach {a} to:({jointed_part} @ center)")  # seated subtree
    if len(free) >= 2 and r.random() < 0.4:            # on another part (`to:` needs a
        a, b = r.sample(free, 2)                       # Frame/Surface, never a bare Solid)
        attaches.append(f"  attach {a} to:({b} @ center)")

    if r.random() < 0.3:                              # chain fold (composed segment sometimes)
        parts.append(f"  part ch{u} = chain count:{r.randint(3, 5)} of "
                     f"{{ {_body_solid(r, p=0.3)} }} |> move {_vec(r, 0.5, 1.1)}")

    if r.random() < 0.3:                              # connect two rings with a strut truss
        nr = r.randint(4, 8); rr = _f(r, 0.4, 0.9)
        lets.append(f"  let ra{u}: FrameSet = ring count:{nr} radius:{rr}")
        lets.append(f"  let rb{u}: FrameSet = ring count:{nr} radius:{rr} "
                    f"|> move (0,0,{_f(r, 0.5, 1.2)})")
        parts.append(f"  part truss{u} = connect ra{u} rb{u} with strut "
                     f"{r.choice(('box', 'cyl'))} 0.06")

    if r.random() < 0.3:                              # a FRAME-CONSUMING stamp closure
        # `place/ring … of { f: Frame -> <geo built FROM f.origin> }` — the copy consumes
        # its placement frame to build world-space geometry (a pipe rising from each ring
        # point), so the stamp binds the real frame (f.origin/.x/.y, not float(idx)) and
        # does NOT re-pose. This is the class that silently DROPPED (f.origin EvalError →
        # part drop) and then double-transformed — a build harness `drop`/degenerate catch.
        n = r.randint(3, 6)
        rad = _f(r, 0.4, 0.9)
        ztop = _f(r, 0.3, 0.7)
        lay = r.choice([f"ring count:{n} radius:{rad}",
                        f"place (ring count:{n} radius:{rad})"])
        # the body READS the frame (f.origin/.x/.y) to build geometry → the copy owns its
        # placement (no re-pose). A cube seated at the frame point, OR a pipe rising from it.
        rr = _f(r, 0.02, 0.05, 3)
        rail = r.choice([f"segment f.origin (f.origin.x, f.origin.y, {ztop})",
                         f"polyline [f.origin, (f.origin.x, f.origin.y, {ztop})]"])
        body = r.choice([
            f"cube {_f(r, 0.05, 0.1)} |> move f.origin",
            f"cube {_f(r, 0.05, 0.1)} |> move (f.origin.x, f.origin.y, {ztop})",
            f"sweep (disc {rr}) along ({rail})"])
        parts.append(f"  part fb{u} = {lay} of {{ f: Frame -> {body} }}")

    if r.random() < 0.35:                             # a layout MOUNTED on a surface (`on`)
        # a roomy metric quad or a curved face, bound as a NAME so the mount exercises the
        # checker's let-hop; `_mount_layout` keeps the pitch sound for the surface's curvature.
        crv = r.random() < 0.35
        lets.append(f"  let srf{u}: Surface = " + (_curved_surface(r) if crv else "quad 1.4 1.4"))
        host = f"srf{u}.back" if r.random() < 0.4 else f"srf{u}"   # mount on a named SIDE
        # `of { e }` seats one kind; `of [a, b]` CYCLES seat kinds per copy (§4) — both
        # sound (prim seats, checker types the bank a Group either way).
        seat = (f"of [sphere {_f(r, 0.04, 0.07)}, cyl {_f(r, 0.03, 0.05)} {_f(r, 0.06, 0.12)}]"
                if r.random() < 0.4 else f"of {{ sphere {_f(r, 0.04, 0.08)} }}")
        parts.append(f"  part mnt{u} = {_mount_layout(r, crv)} on {host} {seat}")

    if r.random() < 0.3:                              # BOUND-range surface sub-patch (§3.6)
        # a `@ (a..b,c..d)` region-mount whose two bands are bound to NAMES (first-class
        # Range) instead of written as literal `..` nodes. The checker/evaluator must
        # detect the band by SORT — a bound range is still a SubSurf region, not a point
        # seat — else the mount is mis-seated (checker rejects OR eval drops the part).
        # Flat metric host so `spread` stays sound and the sub-patch is hole-free.
        a, b = _f(r, 0.1, 0.3), _f(r, 0.7, 0.9)
        c, d = _f(r, 0.1, 0.3), _f(r, 0.7, 0.9)
        lets.append(f"  let sru{u} = {a}..{b}")
        lets.append(f"  let srv{u} = {c}..{d}")
        lets.append(f"  let srfsr{u}: Surface = quad 1.4 1.4")
        parts.append(f"  part smr{u} = grid rows:2 cols:2 spread:(0.3,0.3) "
                     f"on (srfsr{u} @ (sru{u}, srv{u})) of {{ sphere {_f(r, 0.04, 0.07)} }}")

    if r.random() < 0.4:                              # charted marks + relief (§3.9)
        # a roomy plate host with 1–3 marks at RANDOM anchors/sizes — nesting,
        # disjointness, and straddling all arise by chance, and the region law
        # must compose every configuration (the build harness checks the
        # result is finite/manifold; the oracle fuzz in test_geo checks the
        # heights themselves)
        hp = f"plate{u}"
        parts.append(f"  part {hp} = cube ({_f(r, 0.8, 1.2)}, "
                     f"{_f(r, 0.8, 1.2)}, {_f(r, 0.15, 0.3)})")
        finishes.append(f"  surface top{u} = planar on {hp} normal:(0,0,1)")
        verb = r.choice(["emboss", "engrave"])
        wm = (f" with:(material base_colour:{_rgb(r)})" if r.random() < 0.4 else "")
        if r.random() < 0.45:                         # DISTRIBUTED mark (layout-first, §4) —
            # one mark instantiated over a layout; per-index size varies the profile. Kept
            # to ONE distributed mark per host, and the profile is SMALL relative to the
            # layout pitch/ring-arc so adjacent copies don't self-coincide (coincident mark
            # outlines are a legit region-law refusal, not a bug — keep the field clear).
            # Exercises _maybe_distributed_mark + instances() + (ring) θ — the path the
            # profile-first single-mark case can't hit.
            dprof = (f"disc {_f(r, 0.03, 0.06, 3)}" if r.random() < 0.5
                     else f"quad {_f(r, 0.05, 0.1, 3)} {_f(r, 0.05, 0.09, 3)}")
            lay = r.choice([
                f"grid rows:2 cols:{r.randint(2, 3)} spread:(0.28,0.28)",
                f"linear count:{r.randint(2, 3)} spread:0.3",
                f"ring count:{r.randint(4, 6)} radius:{_f(r, 0.2, 0.3)}"])
            k = r.random()
            if k < 0.4:                                # `of { profile }` — one uniform kind
                blk = f"of {{ {dprof} }}"
            elif k < 0.7:                              # `of { i -> … }` — per-index size
                blk = f"of {{ i: index -> disc {_f(r, 0.025, 0.05, 3)} }}"
            else:                                      # `of [p0, p1]` — a mixed-KIND cycle (§4)
                blk = (f"of [disc {_f(r, 0.03, 0.055, 3)}, "
                       f"quad {_f(r, 0.05, 0.09, 3)} {_f(r, 0.05, 0.08, 3)}]")
            finishes.append(f"  surface mk{u}0 = {lay} on top{u} {blk}")
            finishes.append(f"  {verb} mk{u}0 depth:{_f(r, 0.01, 0.05, 3)}{wm}")
        else:                                         # 1–3 single marks at point anchors
            for i in range(r.randint(1, 3)):
                sp = (f"disc {_f(r, 0.05, 0.18)}" if r.random() < 0.5
                      else f"quad {_f(r, 0.08, 0.3)} {_f(r, 0.08, 0.3)}")
                finishes.append(f"  surface mk{u}_{i} = {sp} on top{u} "
                                f"@ ({r.randint(25, 75)}%,{r.randint(25, 75)}%)")
                iwm = (f" with:(material base_colour:{_rgb(r)})"
                       if r.random() < 0.4 else "")
                finishes.append(f"  {r.choice(['emboss', 'engrave'])} mk{u}_{i} "
                                f"depth:{_f(r, 0.01, 0.05, 3)}{iwm}")

    # ~1 in 4 shapes gains a MOUNT-STACK: a small ported unit spun onto a
    # host slab by its own foot, plus a second hinge stacked on the mount
    # whose target sweeps the seat-transport partition (subject port / host
    # no-ref anchor / SIBLING frame read — the creak-1 classes; all three
    # must build and pose without tearing the unit off its seat). The host
    # is a DEDICATED box so its top chart is always measurable — mounting
    # onto random composed solids surfaced the chart-time E-CAP divergence
    # (checker-valid, eval-dropped seat), tracked in the anchor plan's
    # Phase B section, not fuzzed here.
    prelude = ""
    if r.random() < 0.25:
        host = f"fzbase{u}"
        parts.append(f"  part {host} = box (-0.2, -0.2, 0) "
                     f"(0.2, 0.2, {_f(r, 0.1, 0.4)})")
        prelude = (f"fzunit{u} = shape {{\n"
                   f"  part slab = box (-0.06, -0.06, 0) (0.06, 0.06, 0.1)\n"
                   f"  anchor foot = planar on slab normal:(0,0,-1) @ center\n"
                   f"  anchor rim  = axis (segment (-0.07, 0, 0.05) (0.07, 0, 0.05))\n"
                   f"}}\n\n")
        parts.append(f"  part fzmnt{u} = fzunit{u}()")
        joints.append(f"  joint jm{u} = spin fzmnt{u} "
                      f"to:(planar on {host} normal:(0,0,1) @ center) by:foot "
                      f"-> mz{u}: angle in 0..tau = 0")
        tkind = r.random()
        if tkind < 0.4:      # subject-port target (rides the mount seat)
            tgt = f"fzmnt{u}.rim"
        elif tkind < 0.7:    # host-authored no-ref anchor (transported)
            anchors.append(f"  anchor mx{u} = axis (segment (-0.05,0,0.05) (0.05,0,0.05))")
            tgt = f"mx{u}"
        else:                # SIBLING frame read (host truth — never re-seated)
            lets.append(f"  let sib{u}: Frame = planar on {host} "
                        f"normal:(0,0,1) @ center")
            tgt = f"sib{u}.up"
        joints.append(f"  joint jn{u} = hinge fzmnt{u} on jm{u} to:{tgt} "
                      f"-> nz{u}: angle in -1..1 = 0")

    body = params + lets + anchors + parts + joints + finishes + attaches + animates
    return name, _postfreeze(prelude + f"{name} = shape {{\n" + "\n".join(body) + "\n}")


def generate_fnscope(seed: int):
    """A program whose numbers flow through FILE-SCOPE `fn`s — in a geometry slot
    AND a coupled joint driver. This is the r24 drift class: the checker resolved
    file-scope fns for 23 rounds while the evaluator silently skipped the part /
    froze the joint (both now ride EVAL_SKIPS, so fuzz_build flags a regression)."""
    r = random.Random(seed ^ 0x5EED)
    name = f"fuzzfn{seed}"
    zj = _f(r, 0.2, 0.5)
    # `fz_cap` returns a SOLID and a `part` instances it as its WHOLE expression
    # (`part cap = fz_cap(...)`) — the part-calls-a-local-geometry-fn path
    # (`resolve_shape_call` → `_lookup_local_fn`), which the scalar-arg fn calls never
    # exercise. Because THIS is the file's first/only shape, its rig-interface runs
    # before `_sd` is set, so this ALSO regression-guards the `_sd` init crash (a bare
    # `part p = mk()` first shape used to raise AttributeError before check_shape ran).
    src = f"""fn fz_len(a: ratio): distance = {_f(r, 0.1, 0.3)} + {_f(r, 0.2, 0.5)} * a
fn fz_gait(s: angle): angle = {_f(r, 0.1, 0.4)} + {_f(r, 0.2, 0.5)} * sin(s)
fn fz_cap(w: distance): Solid = cube (w, w, {_f(r, 0.05, 0.15)}) |> bevel {_f(r, 0.005, 0.02, 3)}
{name} = shape {{
  param k: ratio in 0..1 = {_f(r, 0.1, 0.9)}
  param phase: angle in 0..tau = 0
  part body = cyl radius:{_f(r, 0.1, 0.3)} height:(fz_len(k))
  part cap = fz_cap({_f(r, 0.1, 0.3)}) |> move (0, 0, {_f(r, 0.3, 0.6)})
  part arm = cube ({_f(r, 0.03, 0.08)}, {_f(r, 0.1, 0.35)}, {_f(r, 0.03, 0.08)}) |> move (0, {_f(r, 0.08, 0.2)}, {zj})
  anchor ax = axis (segment (-0.1, 0, {zj}) (0.1, 0, {zj}))
  joint j = hinge arm to:ax -> b = fz_gait(phase)
  animate phase loop
}}"""
    return name, _postfreeze(src)


_COPLANAR_MODES = ("notch", "cap", "flush_slab", "intersect", "tangent")


def gen_boolean_coplanar(seed: int):
    """ADVERSARIAL boolean-degeneracy source: two axis-aligned boxes booleaned with
    ONE face-plane made EXACTLY coincident. Random operand offsets never align a
    face plane (measure-zero), so the coplanar-coincident-face path the exact CSG
    solver leaves — the soup `realize._weld_coplanar` is meant to fuse (realize.py
    §coincident) — is never fuzzed. This manufactures it: an emboss-relief straddle
    is the §3.9 analog; this is the raw-CSG one. Every case MUST build manifold
    (`ok`) — a leftover over-manifold soup or a crash is a mitigation hole.
    Returns (name, src)."""
    r = random.Random((seed * 0x9E3779B1) & 0xFFFFFFFF)
    name = f"coplanar{seed}"
    mode = _COPLANAR_MODES[seed % len(_COPLANAR_MODES)]
    a = _f(r, 0.4, 0.8, 3)                            # A = box [-a,a]^3
    ax = "xyz"[r.randint(0, 2)]                        # which axis carries the shared face
    sign = r.choice((1.0, -1.0))                       # which A face (+a or -a)
    plane = sign * a                                   # the shared face plane on that axis
    # B's extent on the shared axis: it butts the plane from one side
    depth = _f(r, 0.3, 0.9, 3)
    # partial cross-section (the transversal analog) or full-face (the collinear analog)
    full = (mode == "flush_slab") or (r.random() < 0.3)
    cs = a if full else _f(r, 0.15, a * 0.9, 3)        # B half-size in the OTHER two axes
    off = 0.0 if full else _f(r, -(a - cs), a - cs, 3)  # slide B within A's face

    def span(axis_is_shared):
        # returns (lo, hi) for one axis of B; on the shared axis B butts the plane
        if axis_is_shared:
            if mode in ("notch", "intersect"):        # B reaches INWARD from the plane
                return (min(plane, plane - sign * depth), max(plane, plane - sign * depth))
            return (min(plane, plane + sign * depth), max(plane, plane + sign * depth))  # outward
        return (off - cs, off + cs)

    los, his = [], []
    for axis in "xyz":
        lo, hi = span(axis == ax)
        los.append(lo)
        his.append(hi)
    op = {"notch": "∖", "cap": "∪", "flush_slab": "∪",
          "intersect": "∩", "tangent": "∪"}[mode]
    A = f"box (-{a},-{a},-{a}) ({a},{a},{a})"
    B = (f"box ({_n(los[0])},{_n(los[1])},{_n(los[2])}) "
         f"({_n(his[0])},{_n(his[1])},{_n(his[2])})")
    src = f"{name} = shape {{\n  part p = ({A}) {op} ({B})\n}}"
    return name, _postfreeze(src)


def _n(x):
    return f"{x:.4f}"


_STRADDLE_PRIMS = ("disc", "annulus", "sector")


def gen_revolve_straddle(seed: int):
    """ADVERSARIAL axis-centered flat revolve: a disc/annulus/sector centered ON
    the lathe axis and flat in its spin plane. Revolving it sweeps the profile
    onto ITSELF — stacking coincident copies (over-manifold soup) whose exact
    booleans historically ground Blender for minutes (the seed-28 hang). The
    realizer FOLDS these to the swept flat region (evaluator._revolve_or_fold);
    a random profile is virtually never both axis-centered AND flat, so the fold
    path is otherwise unfuzzed. Includes the `|> bevel |> revolve` variant that
    hides the flat prim behind a cosmetic op. Every case MUST build manifold
    (folded) — a regressed fold produces over-manifold soup (a bare revolve is
    caught by the detector; a boolean over it is the HANG class → sweep it only
    under the isolating fuzz_drive). Returns (name, src)."""
    r = random.Random((seed * 0x85EBCA6B) & 0xFFFFFFFF)
    name = f"straddle{seed}"
    prim = _STRADDLE_PRIMS[seed % len(_STRADDLE_PRIMS)]
    if prim == "disc":
        p = f"disc {_f(r, 0.2, 0.6, 3)}"
    elif prim == "annulus":
        ri = _f(r, 0.1, 0.3, 3)
        p = f"annulus {ri} {_n(ri + _f(r, 0.1, 0.4, 3))}"
    else:
        p = f"sector {_f(r, 0.2, 0.6, 3)} 0 {_f(r, 0.8, 2.5, 3)}"
    # ~40% wrap the flat prim in a cosmetic bevel and/or an axis-symmetric rotz —
    # the fold must peel BOTH to still see the flat prim under the lathe axis
    if r.random() < 0.4:
        p = f"({p}) |> bevel {_f(r, 0.01, 0.05, 3)}"
    if r.random() < 0.4:
        p = f"({p}) |> rotz {_f(r, 0.2, 1.0, 3)}"
    angle = "tau" if r.random() < 0.5 else _f(r, 1.0, 5.0, 3)
    src = f"{name} = shape {{\n  part p = revolve ({p}) {angle}\n}}"
    return name, _postfreeze(src)


_DEGEN_INSTANCE_MODES = ("mirror", "linear", "grid", "radial")


def gen_degenerate_instancing(seed: int):
    """ADVERSARIAL degenerate instancing: a combinator that drops every copy in the
    SAME place — a `mirror` across a plane through a symmetric body, a `linear`/`grid`
    at zero spacing, a `radial` at zero radius around a rotation-symmetric body.
    Random spacings/offsets/radii never land exactly zero (measure-zero), so these
    coincident-copy cases — doubled co-facing faces → within-part W-ZFIGHT — are
    otherwise unfuzzed. Every case MUST raise W-ZFIGHT (verified real guard: the
    within-part pass off → none fire). Returns (name, src)."""
    r = random.Random((seed * 0x27D4EB2F) & 0xFFFFFFFF)
    name = f"degen{seed}"
    mode = _DEGEN_INSTANCE_MODES[seed % len(_DEGEN_INSTANCE_MODES)]
    s = _f(r, 0.2, 0.4, 3)
    box = f"cube ({s},{s},{s})"                       # centred → symmetric about x/y/z
    cyl = f"cyl {_f(r, 0.2, 0.4, 3)} {_f(r, 0.3, 0.6, 3)}"  # rotation-symmetric about z
    if mode == "mirror":
        body = box if r.random() < 0.5 else cyl       # both centred on the mirror plane
        expr = f"mirror axis:{r.choice(('x', 'y'))} of {{ {body} }}"
    elif mode == "linear":
        expr = f"linear count:{r.randint(2, 5)} offset:(0,0,0) of {{ {box} }}"
    elif mode == "grid":
        rows, cols = r.randint(1, 3), r.randint(2, 3)  # rows*cols > 1
        # 2-tuple: a bare `grid`'s `gap:` has no third axis to price — a 3-tuple
        # is E-ARG now (TODO "bare grid SILENTLY DROPS the z of gap:").
        expr = f"grid rows:{rows} cols:{cols} gap:(0,0) of {{ {box} }}"
    else:                                             # radial at r=0 → copies stack at centre
        expr = f"radial count:{r.randint(3, 8)} radius:0 of {{ {cyl} }}"
    return name, _postfreeze(f"{name} = shape {{\n  part p = {expr}\n}}")


_UVCHART_MODES = ("plate", "tall_cyl", "thin_cyl", "wide_plate", "tilted_plate")


def gen_uv_chart(seed: int):
    """ADVERSARIAL uv:chart target: a flat face / cylinder wall textured `uv:chart`
    with degenerate-leaning dimensions — a near-zero radius, a very tall-thin or
    short-fat cylinder (v = height/circumference blows up / collapses), a nearly-
    world-X normal (exercises `_perp_axis`'s fallback), a very thin plate. Random
    dims rarely stress the chart-UV bake's normalize/span guards, so the NaN/inf
    surface (a degenerate axis or zero span writing garbage UVs — a silently black
    texture, not a crash, since the bake try/excepts to box) is otherwise unfuzzed.
    Every case MUST bake FINITE UVs (uv_chart_audit asserts it). Returns (name, src)."""
    r = random.Random((seed * 0x85EBCA6B) & 0xFFFFFFFF)
    name = f"uvchart{seed}"
    mode = _UVCHART_MODES[seed % len(_UVCHART_MODES)]
    # ~half the cases drive ROUGHNESS with a grayscale texture (step 4a) — sometimes an
    # INVERTED or out-of-[0,1] range, to stress the MapRange remap / scalar-socket wiring
    # (a bad range must still render, not NaN the channel). Composes with uv:chart.
    if r.random() < 0.5:
        lo, hi = _f(r, -0.3, 1.3, 3), _f(r, -0.3, 1.3, 3)
        rtex = f"texture pattern:noise scale:{_f(r, 2.0, 20.0, 2)} range:({lo},{hi})"
        decl = f"let paint: Material = material base_colour:(0.6,0.6,0.62) roughness:({rtex})"
    else:
        decl = "let paint: Texture = texture pattern:checker scale:6"
    if mode in ("plate", "wide_plate", "tilted_plate"):
        w = _f(r, 0.02, 0.06, 3) if mode == "plate" else _f(r, 2.0, 6.0, 3)
        h = _f(r, 0.5, 2.0, 3)
        part = f"box (-{w},-{h},-0.05) ({w},{h},0.05)"
        nrm = "(0,0,1)"
        if mode == "tilted_plate":                       # normal ≈ world-X → _perp_axis fallback
            part = f"box (-0.05,-{h},-{w}) (0.05,{h},{w})"
            nrm = "(1,0,0)"
        finish = f"finish (planar on plate normal:{nrm}) with:paint uv:chart"
        body = f"  part plate = {part}\n  {decl}\n  {finish}"
    else:                                                # cylinder walls with extreme aspect
        if mode == "tall_cyl":
            rad, ht = _f(r, 0.05, 0.15, 3), _f(r, 4.0, 8.0, 3)
        else:                                            # thin_cyl: near-zero radius
            rad, ht = _f(r, 0.01, 0.03, 3), _f(r, 0.3, 0.8, 3)
        body = (f"  part post = cyl {rad} {ht}\n  {decl}\n"
                f"  finish (cylindrical on post axis:(0,0,1)) with:paint uv:chart")
    return name, _postfreeze(f"{name} = shape {{\n{body}\n}}")


def generate(seed: int):
    """A random program. An ODD seed goes to `fuzz_sorts`, which is directed by sorts and
    writes the current spelling. An even seed stays here.

    A shape with a few parts of mixed sort. ~45% of the even seeds route to
    the STRUCTURED generator (appearance/rig/animation/mounting), ~5% to the file-scope
    `fn` template; the rest stay on the flat op-ladder that stresses the realizer.
    Returns (name, src)."""
    if seed % 2:
        return _sorts.generate(seed)
    r = random.Random(seed)
    k = r.random()
    if k < 0.45:
        return generate_structured(seed)
    if k < 0.50:
        return generate_fnscope(seed)
    name = f"fuzz{seed}"
    nparts = r.randint(1, 4)
    lines = [f"{name} = shape {{"]
    for i in range(nparts):
        lines.append(f"  part p{i} = {_part_expr(r)}")
    lines.append("}")
    return name, _postfreeze("\n".join(lines))


def valid_program(seed: int, tries: int = 12):
    """Generate from `seed`, mutating the sub-seed until the checker says VALID (no
    E-*). Returns (name, src) or None if no valid program found in `tries`."""
    for t in range(tries):
        name, src = generate(seed * 1001 + 2 * t)      # the parity of `seed` selects the generator
        res = check_text(src, name, base_dir=_sorts.library_dir())
        if not any(d.severity == "error" for d in res.diagnostics):
            return name, src
    return None


# Adversarial-INPUT generators, keyed for the isolating driver (fuzz_drive --gen /
# fuzz_build --one-gen). Each manufactures a degeneracy random floats never reach —
# a coincident boolean face, an axis-centered flat revolve — so a sweep exercises
# the class SEAMS, not the random middle. They build CHECKER-VALID source (unlike the
# soundness gens below), so the build oracle judges them; the `straddle` family is the
# historical HANG class, so sweep it ONLY under fuzz_drive (isolated, wall-clock kill).
ADVERSARIAL_GENERATORS = {
    "coplanar": gen_boolean_coplanar,
    "straddle": gen_revolve_straddle,
    "degen": gen_degenerate_instancing,
    "uvchart": gen_uv_chart,
}


# ---- checker SOUNDNESS: deliberately WRONG programs the checker MUST reject -------- #
# The positive fuzzer only tests the REALIZER on checker-valid programs — it can never
# find a checker SOUNDNESS hole (an invalid program the checker wrongly ACCEPTS, which
# then builds silently-wrong geometry). That is exactly the class of the `box 0.5 0.4`
# gap: a scalar in a corner slot was accepted and broadcast to a degenerate box. Each
# generator below emits ONE known defect and names it; `soundness` asserts an E-* fires.
def _bad_prim_sort(r):
    """A core primitive with ONE arg given the WRONG SORT (scalar↔vector) — must E-SORT
    now that primitive positional args are sort-checked. Returns a full shape body."""
    snippet, why = r.choice([
        lambda: (f"box {_f(r, 0.1, 0.5)} {_f(r, 0.1, 0.5)}", "scalar box corners (the `box w d h` mistake)"),
        lambda: (f"sphere {_vec(r, 0.1, 0.5)}", "vector sphere radius"),
        lambda: (f"cyl {_vec(r, 0.1, 0.5)} {_f(r, 0.2, 0.8)}", "vector cyl radius"),
        lambda: (f"cone {_vec(r, 0.1, 0.4)} {_f(r, 0.2, 0.8)} {_f(r, 0.0, 0.3)}", "vector cone radius_base"),
        lambda: (f"prism {_vec(r, 3, 8)} {_f(r, 0.1, 0.5)} {_f(r, 0.2, 0.7)}", "vector prism sides"),
        lambda: (f"cube (0,0,0) (1,1,1)", "cube given two corners (box's signature) — arity"),
    ])()
    return f"  part p = {snippet}", why


def _bad_metric_mount(r):
    """A metric pitch (`gap`/`offset`) on a SPREAD-ONLY (doubly/variably-curved) surface —
    or its `@`-sub-patch, which inherits the curvature. The chart has no metric-rectangular
    development, so this E-CAPs; it must be caught at CHECK time, not left to a build drop
    (the class the surf-mount fuzz FOUND). Half the time wrap the host in a sub-patch to
    exercise the `@`-unwrap path in `_mount_curved_head`."""
    surf = r.choice([
        "spherical on (sphere 0.7)",
        "conical on (cone 0.5 0.2 1.0)",
        "tubular on (sweep (disc 0.1) along (circle 0.6))",
    ])
    host = f"({surf}) @ (0.2..0.8, 0.2..0.8)" if r.random() < 0.5 else surf
    pitch, why = r.choice([
        ("grid rows:2 cols:2 gap:(0.1,0.1)", "grid metric `gap`"),
        ("linear count:3 offset:(0.12,0,0)", "linear metric `offset`"),
    ])
    body = f"  part p = {pitch} on ({host}) of {{ sphere 0.04 }}"
    return body, f"{why} on a spread-only {surf.split()[0]} surface (curvature varies)"


def _bad_attach_target(r):
    """`attach X to:<Solid>` — a solid is not an anchor (the evaluator needs a
    Frame/Surface/Path). Type-checked silently until the structured fuzzer caught it;
    now E-SORT. Returns a full shape body (attach needs two parts)."""
    return ("  part p0 = cube 0.4\n  part p1 = cube 0.3 |> move (1,0,0)\n"
            "  attach p1 to:p0", "attach to: a Solid (not a Frame/Surface anchor)")


# each entry: (defect-family name, snippet-generator) — extend as new typing rules land
# so a regression that RE-ADMITS the mistake fails the soundness audit loudly. Several
# of these were found BY the fuzzer (the prim-arg sorts by the box render, the attach
# target by the structured generator's realize drops).
_INVALID_GENS = (
    ("prim-arg-sort", _bad_prim_sort),
    ("attach-target-sort", _bad_attach_target),
    ("metric-mount-on-curved", _bad_metric_mount),
)


def generate_invalid(seed: int):
    """A program with ONE deliberate, checker-detectable defect. Returns
    (name, src, why). The checker MUST reject it — a defect that slips through is a
    soundness hole (the `box`-corner bug class). Each gen returns a full shape body."""
    r = random.Random(seed)
    fam, gen = r.choice(_INVALID_GENS)
    body, why = gen(r)
    name = f"bad{seed}"
    src = f"{name} = shape {{\n{body}\n}}"
    return name, _postfreeze(src), f"{fam}: {why}"


def soundness(n: int = 400):
    """Every deliberately-defective program MUST be rejected by the checker. Returns
    (n, holes) where a HOLE is (seed, why, src) for a program the checker WRONGLY
    accepted — a checker soundness gap to close."""
    holes = []
    for s in range(n):
        name, src, why = generate_invalid(s)
        res = check_text(src, name)
        if not any(d.severity == "error" for d in res.diagnostics):
            holes.append((s, why, src))
    return n, holes


# The words that a VALID generated program must use, so that a word which the checker
# accepts can never be absent from the fuzz (the gap that hid the `shell` realizer hole).
# The list is DERIVED from `vocab.py`: a new head, function, constant, unit, joint kind,
# animation mode or named argument that no generator writes makes the coverage audit red.
# The hand-written list before this one said 76 of 76 while 45 words had no program.
COVERAGE_EXCLUDED = {
    **{word: "no kernel builds it (E-UNBUILT)" for word in ("superfrustum", "mesh")},
    **{word: "retired, and both checkers refuse it" for word in ("skin", "field")},
    # No generator writes these yet. `gen_signatures.py` makes a legal call of each one.
    **{word: "only the signature cases have it" for word in (
        "bezier", "boundary", "bounds", "frame", "fuse", "path", "point",
        "reverse", "steps", "stops", "then", "cuts:", "made:", "up:", "alpha:", "colours:",
        "decode:", "emission:", "emission_strength:", "filter:", "flow:", "flow_width:", "frame:",
        "stretch:", "phase:",
        "image:", "ior:", "name:", "pitch:", "range:", "transmission:")},
}


def _vocabulary() -> set[str]:
    # the options of a head are legal by name only; an operand has a position too
    named = {f"{p}:" for sig in _vocab.SIGNATURES.values() for p in sig.options}
    words = (set(_vocab.OPERATOR_HEADS) | set(_vocab.PATH_HEADS) | set(_vocab.SIGNATURES)
             | set(_vocab.SCALAR_FNS) | set(_vocab.CONSTS) | set(_vocab.UNIT_OPS)
             | set(_vocab.JOINT_KINDS) | set(_vocab.JOINT_KIND_SUGAR) | set(_vocab.ANIM_MODES)
             | set(DISTRIBUTIVE_UNARY) | named)
    return words - set(COVERAGE_EXCLUDED)


# Syntax has no table in `vocab.py`, so these forms are listed by hand: `(name, pattern)`.
_COVERAGE_FORMS = {
    "∪": "∪", "∩": "∩", "∖": "∖", "∂": "∂", "∅": "∅",
    "S @ (u, v)": r"@ \([\d.]+, [\d.]+\)",
    "S @ (a..b, c..d)": r"@ \([\d.]+\.\.[\d.]+, ",
    "path @ t": r"\) @ [\d.]+\)",
    "path @ a..b": r"\) @ [\d.]+\.\.[\d.]+\)",
    "edge @ a..b": r"(∂|edges).*\) @ [\d.]+\.\.[\d.]+",
    "@ center": "@ center", "@ axis": "@ axis",
    ".back": r"\.back\b", "facing:": "facing:", "about:": "about:",
    "loft([…])": r"loft\(\[", "ruled:": "ruled:", "hull([…])": r"hull\(\[",
    "flat: true": "flat: true", "fillet:": "fillet:", "segments:": "segments:",
    "selective bevel": r"bevel\(\(?(edges|\(*∂)", "selective round": r"round\(\(?(edges|\(*∂)",
    "faces from": "faces from", "of [cycle]": r"of \[", "binder: index": "index ->",
    "binder: Frame": "Frame ->", "pattern": r"pattern\(", "texture": r"texture\(",
    "material": r"material\(", "count in <…>": "count in <",
    "Solid in <…>": "Solid in <", "Material in <…>": "Material in <",
    "Vec3 in <…>": "Vec3 in <", "Shape in <…>": "Shape in <",
    "a pick by name": r"\(grip: bar", "where": r"\n  where ",
    "import": r"^import ", "port of an instance": r"by: ?foot", "attach": r"\n  attach ",
    "finish": r"\n  finish ", "anchor": r"\n  anchor ", "joint": r"\n  joint ",
    "animate": r"\n  animate ", "emboss": r"\n  emboss ", "engrave": r"\n  engrave ",
    "fn": r"(^|\n)\s*fn ", "fn f(x: S = v)": r"fn \w+\(\w+: \w+ = ", "f, for f()": r"= slab ", "with strut": r"with strut\(",
}
COVERAGE_OPS = _vocabulary() | set(_COVERAGE_FORMS)


def _coverage_pattern(op: str) -> str:
    if op in _COVERAGE_FORMS:
        return _COVERAGE_FORMS[op]
    # a word is bounded on each side; a unit follows its number, and `count:` ends itself
    return (r"(?<!\w)" if op[0].isalnum() else "") + re.escape(op) \
        + (r"(?!\w)" if op[-1].isalnum() else "")


# REALIZER GAPS the fuzzer FOUND (checker-accepts, evaluator DROPS — a checker↔realize
# divergence) and therefore does NOT emit (the positive generator must only emit ops that
# both check AND build, so any fuzz_build drop is a real regression):
#   RESOLVED (r24, same day): `revolve` of a FLAT XY-plane profile (the annulus/sector
#   soup: boundary circles rotation-invariant about +Z → coincident-copy stacks whose
#   exact booleans could HANG Blender 10+ min, the seed-28 swap storm) is now a
#   DEGENERATE-FOLD in the evaluator — the Revolve node is dropped for the flat profile
#   with a build warning (opsem revolve note; covector-law normal transport, so a rotx
#   tip-up still revolves). Static twin W-REVOLVE-FLAT covers annulus/sector too now.
#   fuzz_build gained the over-manifold check (edges >2 faces = degenerate) and
#   aitna.fuzz_drive is the isolated per-seed driver (wall-clock kill + cgroup mem cap).
#   The revolve branch still prefers non-flat profiles (better corpus programs), but a
#   flat one reaching the realizer is now safe by construction.
#   (previously none open) — `edges`/`∂`/`∩` LANDED as first-class Path geometry (sweep rail / map /
#   selective bevel selector), the last of the fill/faces/skin/panel-inset set. (`greeble`
#   was RETIRED — an authorship intent, not a geometry op; `scatter` is the real operator
#   for structured random arrangements.)
# `surf @` + the mount-keyword surface LANDED — `_surf_mount`/`_mount_layout` emit the
#   single-frame seat (`surf @ (u,v)` |> move), the sub-patch region-mount (`@ (a..b,c..d)`),
#   named SIDES (`.front/.back`), and radial/ring/grid/linear layouts (`on S of {…}`) with
#   at:/start:/spread-range — across flat / cardinal-face / cylinder-wall / curved charts.
#   They all BUILD; the one divergence found (metric pitch on a curved surface/sub-patch)
#   is now caught at CHECK and guarded by `_bad_metric_mount`. Emit-and-guard ops.
# `cinematic` is intentionally absent — the keyword is unimplemented (E-NAME). The
# SOUNDNESS audit covers arg-typing regardless of coverage.
#
# COMPOSITION AT COMBINATOR/JOINT/HOST SEAMS (2026-07-05). Coverage guarantees every OP
# is reachable, NOT every COMPOSITION. Several slots used to embed a HARDCODED bare prim
# instead of recursing into the composing generator — dead-zones that made e.g.
# `cylindrical on (cyl |> bevel)`, `ring of { cyl ∖ box }`, a joint on a beveled boolean
# all UNREACHABLE by random sampling (exactly how the `cyl |> bevel` mount drift hid).
# Closed by `_body_solid` (combinator/joint/chain/map bodies + generate_structured parts
# may be COMPOSED solids, not just prims) and `_decorate_host` (mount hosts take the
# chart-PRESERVING wrapper set: bevel/round/move/uniform-scale — NOT booleans/hull, which
# would change/destroy the wall). Coverage/soundness/yield unchanged (500/500); the widened
# space added NO new drop/crash class — only MORE instances of the pre-existing coincident-
# face `degenerate` (below), now reached inside combinators too.
#   RESOLVED (2026-07-05): `hull (group […])` over-manifold soup (150–600+ coincident-face
#   edges, the dominant degenerate, multiplied by any combinator around it) was `_hull`
#   feeding the input FACES to `convex_hull` — every input face on the hull boundary stayed
#   coincident with the new hull face. Fixed by building the hull from the vert cloud ONLY
#   (realize._hull); a hull is a function of its point set. Fuzz-build degenerate dropped
#   8→2 over 200 seeds; regression test asserts a two-prim hull is a clean manifold.
#   RESOLVED (2026-07-05): the "thin collapse" degenerate was `attach X to:(flat @ center)`
#   — `@ center` of a FLAT/degenerate solid (a flat-folded `revolve`) sampled a ZERO-normal
#   frame (singular basis), and seating a part through it collapsed the part to a line.
#   Fixed in `_ev_At`: a degenerate chart-sample normal falls back to the centroid + `+Z`
#   frame (always orthonormal). A related FUZZER-generation bug fixed alongside: `_body_solid`
#   now self-parenthesizes — a top-level boolean body (`(a) ∩ (b)`) with a caller-appended
#   pipe (`{body} |> move`) mis-scoped as `a ∩ (b |> move)` (`|>` binds tighter than `∩`),
#   moving one operand out of overlap → an empty/wrong build. Fuzz-build degenerate 2→1.
#   RESOLVED (2026-07-06): the exact BOOLEAN coincident-face sliver — a near-coplanar nested
#   `∖`/`∩` where two operand faces land on the SAME plane leaves them as overlapping coplanar
#   faces (over-manifold junctions). `realize._clean_coincident` (called after every boolean)
#   merges genuinely-coplanar faces (`dissolve_limit` at 0.001 rad + `remove_doubles`) — the
#   surface is unchanged (a plain/beveled cube and a cyl are untouched, their facets exceed the
#   threshold). `fracture` was ALREADY clean (the fuzzer emits `gap:` > 0 and the realizer
#   kerf recedes cuts gap/2 per side, so shards don't share walls); `scatter` too.
#   RESULT: fuzz_build PASSES 100% — over 450 random valid programs, {ok, annihilated} only, no
#   crash/drop/degenerate/empty. Any future degenerate is a real regression, not baseline noise.


def coverage(n: int = 400):
    """Which COVERAGE_OPS appear in at least one checker-VALID generated program over
    `n` seeds. Returns (seen, missing). Coverage is measured on VALID programs only —
    an op that only ever lands in checker-rejected programs is not actually fuzzed at
    the realize stage (which is exactly how `shell` stayed invisible)."""
    seen = set()
    for s in range(n):
        vp = valid_program(s)
        if vp is None:
            continue
        src = vp[1]
        for op in COVERAGE_OPS:
            if op in seen:
                continue
            if re.search(_coverage_pattern(op), src):
                seen.add(op)
    return seen, COVERAGE_OPS - seen


def unused_words() -> list[str]:
    """The words of `vocab.py` that no committed `.aitna` file uses. A word in this list has
    no real model that shows if it makes sense."""
    import glob
    root = os.path.dirname(os.path.abspath(__file__))
    text = "\n".join(re.sub(r"#.*", "", open(f, encoding="utf-8").read())
                     for f in glob.glob(os.path.join(root, "**", "*.aitna"), recursive=True))
    return sorted(w for w in _vocabulary() if not re.search(_coverage_pattern(w), text))


# --------------------------------------------------------------------------- #
#  finish-coverage audit — MATERIAL propagation through nested instancing      #
# --------------------------------------------------------------------------- #
# The geometry audits above never place a `finish`, so a material-target hole is
# invisible to them. This audit builds nested-instance programs (a shape that
# instances a shape that instances a shape…) where EVERY leaf part is authored
# its OWN `finish`. The invariant: after eval, every realized assembly part must
# carry a part-level finish. A dropped finish — e.g. a sub-shape failing to carry
# a DEEPER instance's finishes (the 2+-level nesting hole where a grandchild part
# renders as clay) — leaves a part UNFINISHED and fails loudly. Optional uniform
# `scale`/`move`/`roty`/`mirror` on the instances guards that transforms don't
# strip the appearance layer either. Pure-Python (evaluator has no bpy dep).
_FC_PRIMS = ("cube", "cyl", "prism")


def _fc_leaf(r) -> str:
    p = r.choice(_FC_PRIMS)
    if p == "cube":
        return f"cube ({_f(r, 0.1, 0.3)}, {_f(r, 0.1, 0.3)}, {_f(r, 0.1, 0.3)})"
    if p == "cyl":
        return f"cyl radius:{_f(r, 0.05, 0.15)} height:{_f(r, 0.1, 0.3)}"
    return f"prism 6 {_f(r, 0.05, 0.15)} {_f(r, 0.1, 0.2)}"


def _fc_xform(r) -> str:
    ops = []
    if r.random() < 0.7:
        ops.append(f"|> move {_vec(r, -0.3, 0.3)}")
    if r.random() < 0.5:                    # UNIFORM scale — the transform the bug rode in on
        ops.append(f"|> scale {_f(r, 0.5, 1.4)}")
    if r.random() < 0.4:
        ops.append(f"|> roty {_f(r, 0.1, 1.0)}")
    return (" " + " ".join(ops)) if ops else ""


def _gen_finish_nest(seed: int):
    """A nested-instance program: shapes s0..s{depth-1}, each instancing the one
    below (plain, transformed, or a mirrored pair) plus its own leaf parts. Every
    leaf is finished; instance CONTAINERS are not (their leaves are finished
    inside). Returns (top_shape_name, source)."""
    r = random.Random((seed * 2654435761) & 0xFFFFFFFF)
    depth = r.randint(2, 3)
    nmat = r.randint(2, 4)
    mats = [f'let m{i}: Material = material name:"M{i}" '
            f'base_colour:({_f(r, 0, 1)}, {_f(r, 0, 1)}, {_f(r, 0, 1)})'
            for i in range(nmat)]
    shapes, prev = [], None
    for lvl in range(depth):
        body, leaves = [], []
        for k in range(r.randint(1, 2)):
            pn = f"p{k}"
            body.append(f"  part {pn} = {_fc_leaf(r)}{_fc_xform(r)}")
            leaves.append(pn)
        if prev is not None:                # instance the shape below
            if r.random() < 0.5:
                body.append(f"  part inst = {prev}(){_fc_xform(r)}")
            else:                           # a mirrored pair — finishes ride both copies
                body.append(f"  part inst = mirror axis:x of "
                            f"{{ {prev}() |> move ({_f(r, 0.1, 0.3)}, 0, 0) }}")
        for pn in leaves:
            body.append(f"  finish {pn} with:m{r.randrange(nmat)}")
        shapes.append(f"s{lvl} = shape {{\n" + "\n".join(body) + "\n}")
        prev = f"s{lvl}"
    return prev, _postfreeze("\n".join(mats) + "\n\n" + "\n\n".join(shapes))


def finish_coverage(n: int = 300):
    """Audit finish propagation through nesting. Returns (checked, failures) with
    failures = [(seed, unfinished_parts, src)]. `checked` counts checker-valid
    generated programs (invalid random combos are skipped, like the other audits)."""
    from .parser_postfreeze import parse
    from .bpy import evaluator as E
    checked, failures = 0, []
    for s in range(n):
        top, src = _gen_finish_nest(s)
        if check_text(src).errors:          # keep only checker-valid programs
            continue
        checked += 1
        try:
            prog = parse(src)
            sd = next(x for x in prog if getattr(x, "name", None) == top)
            parts, _j, _o = E.eval_assembly(sd, {}, program=prog)
            # the full manifest = the top shape's OWN direct finishes (eval_materials)
            # PLUS the propagated sub-instance finishes (EVAL_FINISHES) — the same two
            # sources render.py's build() combines.
            fins = list(E.EVAL_FINISHES) + E.eval_materials(sd, {}, program=prog)
        except Exception as exc:            # eval must not throw on a valid program
            failures.append((s, [f"eval {type(exc).__name__}: {exc}"], src))
            continue
        finished = {f.target[1] for f in fins if f.target and f.target[0] == "part"}
        unfinished = [nm for nm, _ in parts if nm not in finished]
        if unfinished:
            failures.append((s, unfinished, src))
    return checked, failures


# ---- §3.9 relief-relation boundary audit ---------------------------------
# Random relief SOURCE (generate_structured) exercises the INTERIOR of each
# footprint-relation class (62% of multi-mark configs overlap) but never the
# SEAMS between classes: a collinear coincident edge or a crossing landing
# exactly on a boundary sample are measure-zero under random floats — yet that
# seam is exactly where `_fp_relation` bugs live (the r34 straddle-dropped-as-
# coincident was a crossing that hit a perimeter sample). This audit MANUFACTURES
# each boundary case with a known expected class and asserts the classifier — the
# adversarial-alignment counterpart to the random-middle build fuzz.

def _unit(v):
    n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) ** 0.5 or 1.0
    return (v[0] / n, v[1] / n, v[2] / n)


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def _rand_frame(r):
    """A random orthonormal chart frame (o, tu, tv, n) — arbitrary orientation
    and origin, so the audit proves the classifier is frame-invariant, not just
    axis-aligned-at-origin."""
    n = _unit((_f(r, -1, 1, 4), _f(r, -1, 1, 4), _f(r, -1, 1, 4) + 0.01))
    seed = (1.0, 0.0, 0.0) if abs(n[0]) < 0.9 else (0.0, 1.0, 0.0)
    tu = _unit(_cross(n, seed))
    tv = _cross(n, tu)
    o = (_f(r, -2, 2), _f(r, -2, 2), _f(r, -2, 2))
    return o, tu, tv, n


def _fp(o, tu, tv, n, kind, hw, hh):
    return {"o": o, "n": n, "tu": tu, "tv": tv, "kind": kind,
            "hw": hw, "hh": hh, "dz": 0.02, "ztol": 1e-5, "ndot": 0.999}


# each case builds B relative to a base mark A in the shared chart frame, with the
# relation `_fp_relation(A, B)` MUST report (and its reverse) — the seam cases
# (`cross_on_sample`, the coincident pair) are the ones random floats never reach
_RELATION_CASES = ("disjoint", "nested", "straddle", "cross_on_sample",
                   "coincident_butt", "coincident_overlap",
                   "disc_straddle", "disc_nested")


def relief_relation_audit(n: int = 800):
    """Assert `_fp_relation` classifies manufactured boundary configs correctly.
    Returns (checked, failures) with failures = [(seed, case, expected, got)]."""
    from .bpy import evaluator as E
    checked, failures = 0, []
    for s in range(n):
        r = random.Random(s * 2654435761 & 0xFFFFFFFF)
        case = _RELATION_CASES[s % len(_RELATION_CASES)]
        o, tu, tv, nrm = _rand_frame(r)

        def at(x, y):                       # local chart (x,y) → world point
            return (o[0] + x * tu[0] + y * tv[0], o[1] + x * tu[1] + y * tv[1],
                    o[2] + x * tu[2] + y * tv[2])
        disc = case.startswith("disc")
        akind = "disc" if disc else "quad"
        ahw = _f(r, 0.08, 0.2, 4)
        ahh = ahw if disc else _f(r, 0.08, 0.2, 4)
        A = _fp(o, tu, tv, nrm, akind, ahw, ahh)

        if case == "disjoint":
            bhw = _f(r, 0.05, 0.15, 4)
            B = _fp(at(ahw + bhw + _f(r, 0.05, 0.2, 4), _f(r, -0.1, 0.1, 4)),
                    tu, tv, nrm, "quad", bhw, bhw)
            want, want_rev = "disjoint", "disjoint"
        elif case in ("nested", "disc_nested"):        # A strictly inside B
            k = _f(r, 2.0, 3.0, 3)
            B = _fp(at(_f(r, -0.01, 0.01, 4), _f(r, -0.01, 0.01, 4)),
                    tu, tv, nrm, akind, ahw * k, ahh * k)
            want, want_rev = "a_in_b", "b_in_a"
        elif case == "disc_straddle":       # two circles, provably partial overlap
            # centre distance d ∈ (|ra-rb|, ra+rb) ⇒ neither contains the other
            rb = ahw * _f(r, 0.8, 1.2, 3)
            d = (ahw + rb) * _f(r, 0.45, 0.7, 3)
            ang = _f(r, 0.0, 6.28, 3)
            B = _fp(at(d * _cos(ang), d * _sin(ang)), tu, tv, nrm, "disc", rb, rb)
            want, want_rev = "straddle", "straddle"
        elif case == "straddle":            # same-size quad, diagonal offset in
            # (0, 2·extent) ⇒ partial overlap AND no edge collinear (an edge is
            # collinear only at offset 0 or 2·extent, both excluded)
            B = _fp(at(ahw * _f(r, 0.4, 0.8, 3), ahh * _f(r, 0.4, 0.8, 3)),
                    tu, tv, nrm, "quad", ahw, ahh)
            want, want_rev = "straddle", "straddle"
        elif case == "cross_on_sample":
            # the r34 pathology: B square, its LEFT edge on A's top-edge sample
            # x=ahw*2/3, B straddling y=ahh — the crossing (ahw*2/3, ahh) lands
            # EXACTLY on a perimeter sample of A. Must be straddle, not coincident.
            B = _fp(at(ahw * (2.0 / 3.0) + ahw, ahh), tu, tv, nrm, "quad", ahw, ahw)
            want, want_rev = "straddle", "straddle"
        elif case == "coincident_butt":
            # B's left edge exactly collinear with A's right edge (edge-to-edge,
            # interiors disjoint) — a degenerate zero-width wall → refuse
            bhw = _f(r, 0.08, 0.15, 4)
            B = _fp(at(ahw + bhw, 0.0), tu, tv, nrm, "quad", bhw, ahh)
            want, want_rev = "coincident", "coincident"
        else:  # coincident_overlap: same size, top+bottom edges collinear over the
               # overlap (interiors overlap AND a collinear run) → still refuse
            B = _fp(at(ahw * _f(r, 0.3, 0.8, 3), 0.0), tu, tv, nrm, "quad", ahw, ahh)
            want, want_rev = "coincident", "coincident"

        checked += 1
        got = E._fp_relation(A, B)
        got_rev = E._fp_relation(B, A)
        if got != want or got_rev != want_rev:
            failures.append((s, case, f"{want}/{want_rev}", f"{got}/{got_rev}"))
    return checked, failures


def main(argv=None):
    import sys
    args = argv or sys.argv[1:]
    if args and args[0] == "--coverage":
        n = int(args[1]) if len(args) > 1 else 400
        seen, missing = coverage(n)
        print(f"op coverage over {n} seeds: {len(seen)}/{len(COVERAGE_OPS)} ops emitted")
        if missing:
            print(f"  MISSING (checker-known but never generated): {sorted(missing)}")
            return 1
        print("  all covered — no checker↔generator drift")
        words = unused_words()
        print(f"  words that no committed asset uses ({len(words)}): {', '.join(words)}")
        return 0
    if args and args[0] == "--soundness":
        n = int(args[1]) if len(args) > 1 else 400
        checked, holes = soundness(n)
        print(f"checker soundness over {checked} deliberately-invalid programs: "
              f"{checked - len(holes)}/{checked} correctly rejected")
        if holes:
            print(f"  {len(holes)} SOUNDNESS HOLE(S) — the checker WRONGLY accepted:")
            for seed, why, src in holes[:20]:
                print(f"    [seed {seed}] {why}\n      {src.splitlines()[1].strip()}")
            return 1
        print("  no holes — every deliberate defect was rejected")
        return 0
    if args and args[0] == "--relations":
        n = int(args[1]) if len(args) > 1 else 800
        checked, failures = relief_relation_audit(n)
        print(f"relief-relation boundary audit over {checked} manufactured "
              f"seam configs: {checked - len(failures)}/{checked} classified right")
        if failures:
            print(f"  {len(failures)} MISCLASSIFIED (§3.9 _fp_relation seam bug):")
            for seed, case, want, got in failures[:20]:
                print(f"    [seed {seed}] {case}: expected {want}, got {got}")
            return 1
        print("  no seam bugs — every boundary config classified correctly")
        return 0
    if args and args[0] == "--finish":
        n = int(args[1]) if len(args) > 1 else 300
        checked, failures = finish_coverage(n)
        print(f"finish-propagation over {checked} valid nested programs: "
              f"{checked - len(failures)}/{checked} kept every part finished")
        if failures:
            print(f"  {len(failures)} PROGRAM(S) DROPPED A FINISH (part rendered clay):")
            for seed, unfinished, src in failures[:10]:
                print(f"    [seed {seed}] unfinished {unfinished}")
            return 1
        print("  no holes — finishes propagate through every nesting depth")
        return 0
    n = int((args or [200])[0])
    ok = 0
    for s in range(n):
        if valid_program(s):
            ok += 1
    print(f"validity yield: {ok}/{n} seeds produced a checker-valid program")
    return 0


if __name__ == "__main__":
    import sys
    sys.exit(main())
