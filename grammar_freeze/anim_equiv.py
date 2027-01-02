#!/usr/bin/env python3
"""
anim_equiv — the ε ANIMATION differential, PURE-MATH tier: channel classification,
the loop timebase, per-channel sampled curves, node-space TRS curves over time, and
the multi-clip rest-hold contract — all computed WITHOUT Blender, straight from the
Python reference's value-level rig (`aitna/bpy/evaluator.py`, which imports no
`bpy`) and the pure pose/sweep math (`aitna/rigmath.py`).

Sibling of `grammar_freeze/mesh_equiv.py` and `grammar_freeze/material_equiv.py` —
same CLI shape (`--bake-goldens` / `--gate` / `--update-baseline` / `--selftest`),
same ratchet baseline, same stale-binary refusal. It differs from both in ONE
structural way: baking needs no Blender subprocess at all. Channel classification
(`render.resolve_channels`), the loop timebase (`rigmath.loop_timebase`), the
per-frame sweep (`rigmath.sweep_value`) and the pose math (`rigmath.joint_worlds`)
are ALL pure Python — this file re-derives `resolve_channels`'s bucketing directly
off `aitna/bpy/evaluator.py` (never imports `aitna/bpy/render.py`, which pulls in
`bpy` at module scope) and calls `rigmath` for everything numeric. `--bake-goldens`
therefore runs in seconds, in-process, no headless Blender required.

    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py                 # the matrix
    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py --verbose       # + SKIP/FAIL detail
    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py --gate          # ratchet, CI contract
    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py --update-baseline
    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py --selftest      # comparator teeth

    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py --bake-goldens  # writes aitna/golden/anim_equiv/
    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py --bake-check    # re-bake, diff, write nothing
    #   … --only SUBSTR              restrict to matching assets (debugging; never writes goldens)
    #   … --dump-anim FILE           also dump the REFERENCE curves in the proposed
    #                                 `aitna anim --json` contract, for the hook below

    # grade a candidate that is not the CLI (a Rust baker dump, or the reference's
    # own dump — which must come back all-PASS)
    AITNA_ANIM_EQUIV_RUST_JSON=<file.ndjson> PYTHONPATH=. \
        python3 grammar_freeze/anim_equiv.py --only <asset> --verbose


WHY A SEPARATE INSTRUMENT FROM `rigmath_golden.json`
------------------------------------------------------
`aitna/golden/rigmath_golden.json` (`test_rigmath.py`) pins joint/part WORLD
matrices at a HANDFUL of fixed DOF bindings — it validates `joint_local`/
`joint_worlds` at a static pose. It says nothing about: which channel bucket a
name resolves to (survey S2 §1), the loop-timebase rational-lcm computation over
a REAL channel period set (S2 §2a — Rust's denominator search is a DIFFERENT
algorithm than Python's `Fraction.limit_denominator`, untested for divergence
until this file), `sweep_value`'s phase/mode/ease resolution sampled OVER TIME
(S2 §2b/3c), or the rest-hold-of-non-members contract for multi-clip export
(S2 §2c). This file is that gate: `agent-plans` S2, "Proposed golden format for
an `anim_equiv` differential gate".


THE UNIT AND THE VERDICTS
--------------------------
The unit is a CHECK, named `<repo-relpath>::<check-kind>[.<sub>]`, one of:

  * `classify`        — the four-way channel bucketing (S2 §1) for the asset.
  * `timebase`        — `loop_timebase` over this asset's declared channel periods.
  * `curve.<name>`     — one channel's N-phase sampled sweep (S2 §2b/3c), one unit
                        per joint_keyed/coupled/material channel NAME.
  * `joint.<name>`     — one joint's N-phase world-matrix curve (S2 §3c/§4), one
                        unit per joint actuated by a joint_keyed or coupled channel.
  * `clip.<name>`      — one synthetic multi-clip split's member-set, per-clip
                        timebase, and non-member rest-hold contract (S2 §2c).

Per check the verdict is one of:

  * PASS     — every gated field is inside tolerance.
  * SKIP     — the candidate produced no record for this check. TODAY the Rust
               CLI has no `anim` subcommand at all (confirmed: `rust/aitna-cli/
               src/main.rs` dispatches only `compile`/`realize`), so the committed
               baseline is ALL-SKIP — deliberately, the same starting state
               `mesh_equiv`/`material_equiv` began in. The port's progress is the
               SKIP count falling once a baker exists and this file is pointed at
               its `aitna anim --json` output.
  * FAIL     — a gated field is outside tolerance.
  * ref-fail — the Python REFERENCE itself could not evaluate the asset (a parse
               error or an evaluator exception) — recorded by name, never dropped.

`no_shape` mirrors `mesh_equiv`: a corpus file with no top-level `shape` (a
library module) denotes no form and is not graded.


THE STIMULUS SET, AND WHY `resolve_channels` IS RE-DERIVED HERE
-------------------------------------------------------------------
`render.resolve_channels(sd, rig, requested, nodes, base_dir)` is the ONE
classifier — but `aitna/bpy/render.py` imports `bpy` at module scope, so this
file cannot import it without Blender. `resolve_channels`'s own body, however,
touches `rig` (a dict of joint-name → bpy Empty, built by `realize.build_rig`)
ONLY through `name in rig` membership tests — never through the Empty's fields.
So `_resolve_channels_pure` below is `resolve_channels` verbatim with `rig`
replaced by `rig_names = {j["name"] for j in joints}` (`joints` from
`E.eval_assembly`, itself pure). A change to the real function's BUCKETING
LOGIC (not its bpy plumbing) must be mirrored here — `--selftest` and
`--bake-check` are what would notice a silent drift, alongside ordinary code
review of any diff touching `render.resolve_channels`.


THE CORPUS FILTER
-------------------
`target_files()` (shared with `mesh_equiv`) walks every corpus asset; this file
grades only those where the resolved main shape declares at least one `animate`
channel, directly or on an instanced sub-shape copy (`E.shape_animations` or
`E.assembly_animations` non-empty) — the same "asset with `animate`" corpus S2 §5
sized at 101 files.


THE MULTI-CLIP SYNTHESIS
---------------------------
No corpus asset declares `--clip` — that is an EXPORT-time CLI flag (`export.py`
`--clip NAME=chan,chan`), not language surface, so there is nothing to read off
the source. For any asset with >= 2 joint_keyed/coupled channels this file
SYNTHESIZES a deterministic two-clip split (channels sorted by name, first half
in clip `a`, the rest in clip `b`) and pins, per clip: the member channel/joint
sets, `loop_timebase` over ONLY that clip's member periods (S2 §2b — NOT the
whole asset's timebase), and the REST-HOLD world matrix of every joint the clip
does not drive (S2 §2c: `bake_clips`'s `_restore_hold` pass) — every non-member
keeps its rest DOF, so the golden's rest-hold values are `joint_worlds` at the
all-rest DOF map, which is also this file's `rest_pose` block for the WHOLE rig.


THE SAMPLING RECIPE
----------------------
`N_PHASES = 17` (prime, so a `pingpong` fold's symmetry cannot alias a bug into
looking like a pass — S2 §6 rec). For channel NAME with meta `m` and the asset's
shared loop timebase `T`: `cyc = max(1, round(T / m["period"]))` if both `T` and
`m["period"]` are set, else `1` (`render.drive_rig`'s `cyc` closure, ported
verbatim). The curve is `render.sweep_values(m, N_PHASES, cyc)` — i.e.
`rigmath.sweep_value(m, (i / N_PHASES) * cyc)` for `i` in `0 .. N_PHASES-1`. This
is the SAME `i / frames` convention (not `i / (frames - 1)`) S2 §3c documents:
the last sample sits one step short of a full cycle, by design (the loop-seam
contract) — `--selftest` pins this exactly, so nobody "fixes" it later.

For each phase index the per-joint world matrix is computed from a DOF map built
by starting at every joint's REST `dof_value` (`E.eval_assembly(sd, {})`'s own
resolved rest, params `{}` — the same baseline `render.build(nodes, {})` uses),
then overriding: a joint_keyed channel's own joint gets that phase's swept value
directly; a coupled channel's target joints get `E.dof_values(sd, {driver: s})`
at that phase's swept driver value `s` (`render.drive_rig`'s coupled branch,
ported verbatim — this is the one place per-phase re-assembly happens, since a
coupled DOF is a function of the driver, not a direct sweep).


THE TOLERANCE TABLE
--------------------
  field                tolerance   why
  -------------------  ----------  --------------------------------------------
  classification        exact       a bucket is a discrete routing decision
  loop_secs              abs 1e-9    matches `rigmath_golden.json`'s own pin —
                                     pure-rational arithmetic on both reference
                                     paths, no float accretion to absorb.
  channel curve value    abs 1e-9    ditto: `sweep_value` is closed-form, not
                                     integrated or iterated.
  joint world matrix     abs 1e-9    matches `rigmath_golden.json`.
  clip member sets       exact       a routing decision, like classification.
  clip rest-hold matrix  abs 1e-9    same as any world matrix above.

Tighter than `mesh_equiv`/`material_equiv` on purpose: those gate a Blender f32
bake against an f64 kernel, so their floor is Blender's storage precision. This
gate compares two PURE f64 computations of the same closed-form arithmetic —
`rigmath_golden.json`'s 1e-9 is the right floor to match, not a new number.


THE JSON CONTRACT FOR THE FUTURE `aitna anim --json` (PROPOSED, UNBUILT)
----------------------------------------------------------------------------
Mirrors `mesh_equiv`/`material_equiv`: the Rust side emits RAW curves, this file
computes nothing extra from them (no second metric implementation) beyond the
same rounding this file already applies to its own reference.

    aitna anim --json <file.aitna>         → ONE JSON object on stdout
    aitna anim --json <dir>                → NDJSON, one object per file

Success (one object; see `_asset_record` below for the exact field set this file
reads back — a future baker matches these key names verbatim):

    {"aitna_anim": 1,
     "path": "aitna/eval/programs/beam_scanner.aitna",
     "shape": "beam_scanner",
     "channels": {"joint_keyed": ["glide", "aim"], "coupled": [],
                  "material": [], "geom": []},
     "loop_secs": 4.8,
     "n_phases": 17,
     "channel_cyc": {"glide": 1, "aim": 2},
     "channel_curve": {"glide": [0.0, 0.0338, …], "aim": [-0.6, -0.559, …]},
     "joint_curves": {"glide": [[1,0,0,1.02,…], …], "aim": [[…], …]},
     "rest_pose": {"glide": [1,0,0,1.02,…], "aim": […]},
     "clips": [{"name": "a", "members": ["aim"], "member_joints": ["aim"],
                "loop_secs": 2.4, "rest_hold": {"glide": [1,0,0,1.02,…]}}]}

Asset the candidate cannot handle: `{"path": "...", "error": "..."}`, same rule
as `aitna realize --json` (exit code 0 even when every asset errored).


THE RATCHET
-----------
`grammar_freeze/anim_equiv_baseline.json` pins the counts, same `--gate`/
`--update-baseline` discipline as the sibling gates. Today's baseline is
ALL-SKIP (no Rust `anim` subcommand exists) — recorded so the port's progress
(the SKIP count falling as a Rust baker lands) is measurable from commit to
commit.

A resolved Rust binary must be NEWER than `rust/**` (`rust_bin.assert_fresh`,
imported unmodified from `grammar_freeze/rust_bin.py`); a stale one is refused
with exit 2, for the reason that file documents.
"""
from __future__ import annotations

import json
import math
import os
import sys
import time

_REPO_BOOTSTRAP = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if _REPO_BOOTSTRAP not in sys.path:
    sys.path.insert(0, _REPO_BOOTSTRAP)

# Reused UNMODIFIED from mesh_equiv — pure, generic, no mesh-specific behavior.
from grammar_freeze.mesh_equiv import (   # noqa: E402
    REPO, TARGET_GLOBS, corpus, target_files, slug_of, _write_json,
)

from aitna import clips as CL
from aitna import ast as A                      # noqa: E402
from aitna import picks, rigmath                 # noqa: E402
from aitna.parser_postfreeze import parse        # noqa: E402
from aitna.bpy import evaluator as E             # noqa: E402

GOLDEN_DIR = corpus.golden_dir(os.path.join(REPO, "aitna", "golden", "anim_equiv"))
INDEX_PATH = os.path.join(GOLDEN_DIR, "index.json")
BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "anim_equiv_baseline.json")

# ---------------------------------------------------------------- the recipe
N_PHASES = 17          # prime — a pingpong fold's symmetry cannot alias a bug
ROUND = 9              # decimal places — matches aitna/golden/rigmath_golden.json

# ------------------------------------------------------------- the tolerances
TOL = 1.0e-9            # matches rigmath_golden.json's own pinned tolerance

NO_SHAPE = "no top-level shape to realize (a library module)"


class _NoShape(Exception):
    def __str__(self) -> str:
        return NO_SHAPE


def _r(x: float) -> float:
    v = round(float(x), ROUND)
    return 0.0 if v == 0.0 else v


def _rvec(vs) -> list:
    return [_r(x) for x in vs]


# =============================================================== reference core ==
# Pure Python, no bpy. `_resolve_channels_pure` is `render.resolve_channels`
# verbatim with the bpy-keyed `rig` dict replaced by a name SET — see the module
# docstring's "why re-derived here" section for the exact equivalence argument.

def _pick_anim_param_pure(sd, requested, nodes, base_dir):
    """Verbatim port of `render.pick_anim_param` (no bpy touched by the original
    either — it only calls `E.shape_animations`/`E.shape_params`)."""
    anims = E.shape_animations(sd, nodes, base_dir)
    params = E.shape_params(sd, nodes, base_dir)
    by_name = {a["name"]: a for a in anims}
    if requested:
        if requested in by_name:
            a = by_name[requested]
            return requested, {**params.get(requested, {}), **a, "declared": True}
        return requested, params.get(requested, {})
    if anims:
        a = anims[0]
        return a["name"], {**params.get(a["name"], {}), **a, "declared": True}
    for nm, v in params.items():
        if v["kind"] == "angle":
            return nm, v
    for nm, v in params.items():
        if isinstance(v["domain"], tuple):
            return nm, v
    return None, {}


def _resolve_channels_pure(sd, rig_names, requested, nodes, base_dir):
    """Verbatim port of `render.resolve_channels`'s BUCKETING LOGIC — `rig` (a
    dict of joint-name -> bpy Empty in the original) is replaced by `rig_names`
    (a `set` of joint names), since the original touches `rig` only via
    `name in rig`. Returns (joint_keyed, coupled, material, geom) exactly like
    the original: joint_keyed/material as [(name, meta)], coupled as
    [(name, meta, [target joint names])], geom as [(name, meta)] or
    [(name, meta, [])] for a driver with no rig-resident target."""
    anims = E.shape_animations(sd, nodes, base_dir)
    params = E.shape_params(sd, nodes, base_dir)
    chans = [(a["name"], {**params.get(a["name"], {}), **a, "declared": True})
             for a in anims]
    seen = {n for n, _ in chans}
    chans += [(a["name"], {**a, "declared": True})
              for a in E.assembly_animations(sd, {}, nodes, base_dir)
              if a["name"] not in seen]
    clocks = E.clock_channels(sd, nodes, base_dir)
    chans += list({CL.key(c): (c[0], c[1]) for b in clocks for c in b}.values())
    chans = CL.view(chans)               # one record has one line for a joint
    if requested:
        chans = [c for c in chans if c[0] == requested]
        if not chans:
            nm, meta = _pick_anim_param_pure(sd, requested, nodes, base_dir)
            chans = [(nm, meta)] if nm else []
    elif not chans:
        nm, meta = _pick_anim_param_pure(sd, None, nodes, base_dir)
        chans = [(nm, meta)] if nm else []
    drivers = E.assembly_drivers(sd, {}, nodes, base_dir)
    mat_drivers = E.material_drivers(sd, nodes, base_dir)
    joint_keyed, coupled, material, geom = [], [], [], []
    for name, meta in chans:
        dof_of = E.animated_joint(sd, name)
        if name in rig_names:
            joint_keyed.append((name, meta))
        elif dof_of in rig_names:
            joint_keyed.append((name, {**meta, "joint": dof_of}))
        elif name in drivers:
            targets = [jn for jn in drivers[name] if jn in rig_names]
            (coupled if targets else geom).append(
                (name, meta, targets) if targets else (name, meta))
            if targets and name in mat_drivers:   # one clock can turn an arm AND
                material.append((name, meta))     # blink a lamp
        elif name in mat_drivers:
            material.append((name, meta))
        elif not E.is_clock(name):
            geom.append((name, meta))
    left = set(map(CL.key, chans))
    for own, more in zip((coupled, material, geom), clocks):
        own += [c for c in more if CL.key(c) in left]
    return joint_keyed, coupled, material, geom


def _channel_cyc(meta: dict, T) -> int:
    """`render.drive_rig`'s `cyc` closure, ported verbatim: the number of FULL
    cycles this channel completes over the shared loop `T`."""
    if T and meta.get("period"):
        return max(1, round(T / meta["period"]))
    return 1


def _channel_curve(meta: dict, cyc: int, n: int = N_PHASES) -> list:
    """`render.sweep_values(meta, n, cyc)`, computed via `rigmath.sweep_value` —
    the pure mirror both the reference render path and any port must reproduce.
    `i / n` (NOT `i / (n - 1)`): index `n - 1` sits one step short of a full
    cycle — the loop-seam contract (survey S2 §3c), deliberate and pinned."""
    ease = meta.get("ease")
    return [_r(rigmath.sweep_value(meta, (i / n) * cyc, ease)) for i in range(n)]


def _rest_dof_map(joints: list) -> dict:
    return {j["name"]: float(j.get("dof_value", 0.0)) for j in joints}


def bake_asset(rel: str, sd: A.ShapeDef, nodes: list, base_dir: str) -> dict:
    """The full pure-math record for one asset — everything `compare_asset`
    grades. Raises on an evaluator fault (caller records it as ref-fail)."""
    parts, joints, part_owner = E.eval_assembly(sd, {}, program=nodes, base_dir=base_dir)
    rig_names = {j["name"] for j in joints}
    joint_keyed, coupled, material, geom = _resolve_channels_pure(
        sd, rig_names, None, nodes, base_dir)

    channels = {
        "joint_keyed": sorted(n for n, _ in joint_keyed),
        "coupled": sorted(n for n, _, _ in coupled),
        "material": sorted(n for n, _ in material),
        "geom": sorted((n for n, *_ in geom)),
    }

    metas = [m for _, m in joint_keyed] + [m for _, m, _ in coupled]
    T = rigmath.loop_timebase([m.get("period") for m in metas])

    rest_map = _rest_dof_map(joints)
    channel_cyc: dict = {}
    channel_curve: dict = {}
    # per-phase DOF override, per channel — direct for joint_keyed, re-assembled
    # per phase for coupled (render.drive_rig's coupled branch).
    dof_overrides: dict = {jn: [rest_map.get(jn, 0.0)] * N_PHASES for jn in rig_names}
    for name, meta in joint_keyed:
        cyc = _channel_cyc(meta, T)
        channel_cyc[name] = cyc
        curve = _channel_curve(meta, cyc)
        channel_curve[name] = curve
        dof_overrides[meta.get("joint", name)] = curve
    for name, meta, targets in coupled:
        cyc = _channel_cyc(meta, T)
        channel_cyc[name] = cyc
        curve = _channel_curve(meta, cyc)
        channel_curve[name] = curve
    # A joint can read two drivers, so each phase has ALL of them at their values (AF-496). A
    # line on the joint itself replaces the value that a param gives it.
    own = {meta.get("joint", name) for name, meta in joint_keyed}
    driven = {jn for *_, targets in coupled for jn in targets} - own
    for jn in driven:
        dof_overrides[jn] = []
    for i in range(N_PHASES if driven else 0):
        dv = E.dof_values(sd, {name: channel_curve[name][i] for name, *_ in coupled},
                          program=nodes, base_dir=base_dir)
        for jn in driven:
            dof_overrides[jn].append(dv.get(jn, rest_map.get(jn, 0.0)))
    for name, meta in material:
        cyc = _channel_cyc(meta, T)
        channel_cyc[name] = cyc
        channel_curve[name] = _channel_curve(meta, cyc)

    actuated = sorted({m.get("joint", n) for n, m in joint_keyed} | {jn for *_, targets in coupled for jn in targets})
    joint_curves: dict = {jn: [] for jn in actuated}
    for i in range(N_PHASES):
        dofs = {jn: dof_overrides[jn][i] for jn in rig_names}
        jw = rigmath.joint_worlds(joints, dofs)
        for jn in actuated:
            joint_curves[jn].append(_rvec(jw[jn].m) if jn in jw else None)

    rest_jw = rigmath.joint_worlds(joints, rest_map)
    rest_pose = {jn: _rvec(m.m) for jn, m in rest_jw.items()}

    clips = _synth_clips(joint_keyed, coupled, joints, rest_map, rest_jw)

    return {
        "shape": sd.name,
        "channels": channels,
        "loop_secs": (_r(T) if T is not None else None),
        "n_phases": N_PHASES,
        "channel_cyc": channel_cyc,
        "channel_curve": channel_curve,
        "joint_curves": joint_curves,
        "rest_pose": rest_pose,
        "clips": clips,
    }


def _synth_clips(joint_keyed, coupled, joints, rest_map, rest_jw) -> list:
    """Two deterministic synthetic clips (S2 §2b/§2c — no corpus asset declares
    `--clip`; it is an export-time CLI flag, not language surface). Only emitted
    when there are >= 2 joint_keyed/coupled channels to split meaningfully."""
    members = ([("joint", n, m, [m.get("joint", n)]) for n, m in joint_keyed]
              + [("coupled", n, m, t) for n, m, t in coupled])
    if len(members) < 2:
        return []
    members.sort(key=lambda x: x[1])
    mid = (len(members) + 1) // 2
    all_joint_names = {j["name"] for j in joints}
    clips = []
    for tag, group in (("a", members[:mid]), ("b", members[mid:])):
        if not group:
            continue
        member_names = sorted(n for _, n, _, _ in group)
        member_joints = sorted({jn for *_, targets in group for jn in targets})
        periods = [m.get("period") for _, _, m, _ in group]
        clip_T = rigmath.loop_timebase(periods)
        non_members = sorted(all_joint_names - set(member_joints))
        rest_hold = {jn: _rvec(rest_jw[jn].m) for jn in non_members if jn in rest_jw}
        clips.append({
            "name": tag,
            "members": member_names,
            "member_joints": member_joints,
            "loop_secs": (_r(clip_T) if clip_T is not None else None),
            "rest_hold": rest_hold,
        })
    return clips


# ================================================================== comparator ==
def _cmp_num(ref, cand, field: str, tol: float = TOL) -> list:
    if ref is None or cand is None:
        return [] if ref is cand else [(field, f"{field} ref={ref!r} cand={cand!r}")]
    if abs(float(ref) - float(cand)) > tol:
        return [(field, f"{field} ref={ref!r} cand={cand!r}")]
    return []


def _cmp_vec(ref, cand, field: str, tol: float = TOL) -> list:
    if ref is None or cand is None:
        return [] if ref is cand else [(field, f"{field} ref={ref!r} cand={cand!r}")]
    if len(ref) != len(cand):
        return [(field, f"{field} length ref={len(ref)} cand={len(cand)}")]
    for i, (a, b) in enumerate(zip(ref, cand)):
        if abs(a - b) > tol:
            return [(field, f"{field}[{i}] ref={a} cand={b}  |Δ|={abs(a - b):.3g}")]
    return []


def compare_asset(ref: dict, cand: dict, verbose: bool = False) -> dict:
    """{check_kind: [(field, msg), …]} — one entry per graded check-unit, empty
    list == PASS. `check_kind` is what the CLI counts as one unit (`classify`,
    `timebase`, `curve.<name>`, `joint.<name>`, `clip.<name>`)."""
    out: dict = {}

    bad = []
    for bucket in ("joint_keyed", "coupled", "material", "geom"):
        rs, cs = set(ref["channels"].get(bucket, [])), set(cand["channels"].get(bucket, []))
        if rs != cs:
            bad.append((f"channels.{bucket}",
                        f"channels.{bucket} ref={sorted(rs)!r} cand={sorted(cs)!r}"))
    out["classify"] = bad

    out["timebase"] = _cmp_num(ref.get("loop_secs"), cand.get("loop_secs"), "loop_secs")

    curve_names = sorted(set(ref.get("channel_curve", {})) | set(cand.get("channel_curve", {})))
    for name in curve_names:
        rv, cv = ref.get("channel_curve", {}).get(name), cand.get("channel_curve", {}).get(name)
        out[f"curve.{name}"] = _cmp_vec(rv, cv, f"channel_curve.{name}")

    joint_names = sorted(set(ref.get("joint_curves", {})) | set(cand.get("joint_curves", {})))
    for jn in joint_names:
        rc, cc = ref.get("joint_curves", {}).get(jn), cand.get("joint_curves", {}).get(jn)
        bad = []
        if rc is None or cc is None:
            if rc is not cc:
                bad.append((f"joint.{jn}", f"joint_curves.{jn} ref={rc!r} cand={cc!r}"))
        elif len(rc) != len(cc):
            bad.append((f"joint.{jn}", f"joint_curves.{jn} length ref={len(rc)} cand={len(cc)}"))
        else:
            for i, (a, b) in enumerate(zip(rc, cc)):
                m = _cmp_vec(a, b, f"joint_curves.{jn}[{i}]")
                if m:
                    bad.extend(m)
                    break
        out[f"joint.{jn}"] = bad

    rclips = {c["name"]: c for c in ref.get("clips", [])}
    cclips = {c["name"]: c for c in cand.get("clips", [])}
    for name in sorted(set(rclips) | set(cclips)):
        rc, cc = rclips.get(name), cclips.get(name)
        bad = []
        if rc is None or cc is None:
            bad.append((f"clip.{name}", f"clip {name} ref={'present' if rc else None} "
                                        f"cand={'present' if cc else None}"))
        else:
            if rc["members"] != cc["members"]:
                bad.append((f"clip.{name}",
                            f"clip {name} members ref={rc['members']} cand={cc['members']}"))
            if rc["member_joints"] != cc["member_joints"]:
                bad.append((f"clip.{name}",
                            f"clip {name} member_joints ref={rc['member_joints']} "
                            f"cand={cc['member_joints']}"))
            bad.extend(_cmp_num(rc.get("loop_secs"), cc.get("loop_secs"),
                                f"clip.{name}.loop_secs"))
            rh, ch = rc.get("rest_hold", {}), cc.get("rest_hold", {})
            for jn in sorted(set(rh) | set(ch)):
                bad.extend(_cmp_vec(rh.get(jn), ch.get(jn), f"clip.{name}.rest_hold.{jn}"))
        out[f"clip.{name}"] = bad
    return out


# --------------------------------------------------------- comparator selftest
def _synthetic_asset() -> dict:
    """A hand-built two-channel record (one joint_keyed hinge, one coupled slide
    via a driver targeting two joints) — exercises every check kind without
    needing a corpus file."""
    hinge = {"kind": "angle", "domain": (0.0, math.pi), "mode": "pingpong",
             "period": 2.0}
    slide = {"kind": "distance", "domain": (0.0, 1.0), "mode": "loop",
             "period": 4.0}
    joints = [
        {"name": "swivel", "kind": "hinge", "pivot": (0.0, 0.0, 0.0),
         "axis": (0.0, 0.0, 1.0), "dof_value": 0.0, "parent": None},
        {"name": "grip_l", "kind": "slide", "pivot": (0.0, 0.0, 0.0),
         "axis": (1.0, 0.0, 0.0), "dof_value": 0.0, "parent": None},
        {"name": "grip_r", "kind": "slide", "pivot": (0.0, 1.0, 0.0),
         "axis": (1.0, 0.0, 0.0), "dof_value": 0.0, "parent": None},
    ]
    rest_map = _rest_dof_map(joints)
    T = rigmath.loop_timebase([hinge["period"], slide["period"]])
    cyc_h, cyc_s = _channel_cyc(hinge, T), _channel_cyc(slide, T)
    curve_h, curve_s = _channel_curve(hinge, cyc_h), _channel_curve(slide, cyc_s)
    joint_curves = {"swivel": [], "grip_l": [], "grip_r": []}
    for i in range(N_PHASES):
        dofs = dict(rest_map)
        dofs["swivel"] = curve_h[i]
        dofs["grip_l"] = curve_s[i]
        dofs["grip_r"] = curve_s[i]
        jw = rigmath.joint_worlds(joints, dofs)
        for jn in joint_curves:
            joint_curves[jn].append(_rvec(jw[jn].m))
    rest_jw = rigmath.joint_worlds(joints, rest_map)
    rest_pose = {jn: _rvec(m.m) for jn, m in rest_jw.items()}
    clips = [
        {"name": "a", "members": ["grip"], "member_joints": ["grip_l", "grip_r"],
         "loop_secs": _r(rigmath.loop_timebase([slide["period"]])),
         "rest_hold": {"swivel": rest_pose["swivel"]}},
        {"name": "b", "members": ["swivel"], "member_joints": ["swivel"],
         "loop_secs": _r(rigmath.loop_timebase([hinge["period"]])),
         "rest_hold": {"grip_l": rest_pose["grip_l"], "grip_r": rest_pose["grip_r"]}},
    ]
    return {
        "shape": "synthetic",
        "channels": {"joint_keyed": ["swivel"], "coupled": ["grip"],
                     "material": [], "geom": []},
        "loop_secs": _r(T),
        "n_phases": N_PHASES,
        "channel_cyc": {"swivel": cyc_h, "grip": cyc_s},
        "channel_curve": {"swivel": curve_h, "grip": curve_s},
        "joint_curves": joint_curves,
        "rest_pose": rest_pose,
        "clips": clips,
    }


def selftest() -> list:
    """Non-empty list of failure messages if the comparator lost its teeth."""
    import copy
    bad: list = []
    ref = _synthetic_asset()

    def case(name: str, cand: dict, want_kind: str, want_fail: bool):
        got = compare_asset(ref, cand)
        got_bad = got.get(want_kind, [])
        if bool(got_bad) is not want_fail:
            bad.append(f"{name}: expected {want_kind} to "
                       f"{'FAIL' if want_fail else 'PASS'}, "
                       f"got {'FAIL' if got_bad else 'PASS'}")

    case("identical", copy.deepcopy(ref), "classify", False)

    c = copy.deepcopy(ref)
    c["channels"]["joint_keyed"] = []
    c["channels"]["geom"] = ["swivel"]
    case("channel reclassified joint_keyed -> geom", c, "classify", True)

    c = copy.deepcopy(ref)
    c["loop_secs"] = ref["loop_secs"] + 1e-6
    case("loop_secs moved 1e-6", c, "timebase", True)

    c = copy.deepcopy(ref)
    c["loop_secs"] = ref["loop_secs"] + 1e-12
    case("loop_secs moved 1e-12 (inside tol)", c, "timebase", False)

    c = copy.deepcopy(ref)
    c["channel_curve"]["swivel"][3] += 1e-6
    case("curve value moved 1e-6", c, "curve.swivel", True)

    c = copy.deepcopy(ref)
    c["joint_curves"]["grip_l"][5][3] += 1e-6
    case("joint matrix moved 1e-6", c, "joint.grip_l", True)

    c = copy.deepcopy(ref)
    c["clips"][0]["member_joints"] = ["grip_l"]
    case("clip member set shrunk", c, "clip.a", True)

    c = copy.deepcopy(ref)
    c["clips"][0]["rest_hold"]["swivel"][0] += 1e-6
    case("clip rest-hold moved 1e-6", c, "clip.a", True)

    # loop-seam contract: index N_PHASES-1 must sit ONE STEP SHORT of a full
    # cycle, never literally at phase 1.0. A "fix" to i/(n-1) would break this.
    dom = (0.0, math.pi)
    meta = {"kind": "angle", "domain": dom, "mode": "once", "period": None}
    curve = _channel_curve(meta, 1)
    if abs(curve[-1] - dom[1]) < 1e-9:
        bad.append("loop-seam contract broken: the last sampled phase reached "
                   "the domain's hi endpoint exactly — should be one step short "
                   "(i/n, not i/(n-1))")
    expect_last = dom[0] + (dom[1] - dom[0]) * ((N_PHASES - 1) / N_PHASES)
    if abs(curve[-1] - expect_last) > 1e-9:
        bad.append(f"loop-seam contract: last sample {curve[-1]} != expected "
                   f"{expect_last} (i/n convention)")

    return bad


# ============================================================== golden files ==
def golden_path(rel: str) -> str:
    return os.path.join(GOLDEN_DIR, slug_of(rel) + ".json")


def load_golden(rel: str) -> dict | None:
    try:
        with open(golden_path(rel)) as fh:
            return json.load(fh)
    except FileNotFoundError:
        return None


def load_index() -> dict | None:
    try:
        return corpus.read_index(INDEX_PATH)
    except FileNotFoundError:
        return None


def golden_doc(rel: str, rec: dict) -> dict:
    return {
        "_": ("Pure-Python animation golden — NO Blender involved. Regenerate "
              "with: PYTHONPATH=. python3 grammar_freeze/anim_equiv.py "
              "--bake-goldens. A moved number is a reviewed claim about the "
              "Python reference's channel classification, loop timebase, "
              "sweep curves, or pose math."),
        "asset": rel,
        **rec,
    }


def write_golden(rel: str, rec: dict) -> None:
    _write_json(golden_path(rel), golden_doc(rel, rec))


# =========================================================== the (pure) bake ==
def _load_asset(rel: str):
    """(sd, nodes, base_dir) for one corpus file, or raise `_NoShape` / any
    parse/lookup exception (the caller records it as ref-fail)."""
    path = os.path.join(REPO, rel)
    src = open(path).read()
    nodes = picks.program(parse(src), os.path.dirname(path))
    if not any(isinstance(n, A.ShapeDef) for n in nodes):
        raise _NoShape(rel)
    shapes = [n for n in nodes if isinstance(n, A.ShapeDef)]
    main_name = os.path.basename(rel)[:-len(".aitna")]
    sd = next((s for s in shapes if s.name == main_name), shapes[-1])
    base_dir = os.path.dirname(path)
    return sd, nodes, base_dir


def _is_animated(sd: A.ShapeDef, nodes: list, base_dir: str) -> bool:
    """True when the resolved main shape declares (or instances a copy that
    stamps) at least one `animate` channel — the S2 §5 corpus filter."""
    if E.shape_animations(sd, nodes, base_dir):
        return True
    return bool(E.assembly_animations(sd, {}, nodes, base_dir)
                or E.assembly_clocks(sd, nodes, base_dir))


def bake_goldens(write: bool, verbose: bool, only: str | None = None,
                 dump_path: str | None = None) -> int:
    rels = [r for r in target_files() if only is None or only in r]
    if not rels:
        print(f"no corpus asset matches --only {only!r}", file=sys.stderr)
        return 2
    print(f"scanning {len(rels)} corpus assets for `animate` channels (pure Python) …")
    ref_fail: dict = {}
    no_shape: list = []
    animated: dict = {}
    for rel in rels:
        try:
            sd, nodes, base_dir = _load_asset(rel)
            if not _is_animated(sd, nodes, base_dir):
                continue
            rec = bake_asset(rel, sd, nodes, base_dir)
            animated[rel] = rec
        except _NoShape:
            no_shape.append(rel)
        except BaseException as ex:                # noqa: BLE001
            ref_fail[rel] = f"{type(ex).__name__}: {str(ex)[:200]}"
    print(f"  {len(animated)}/{len(rels)} assets declare `animate`; "
          f"ref-fail {len(ref_fail)}; library modules (no shape) {len(no_shape)}")

    if dump_path:
        with open(dump_path, "w") as fh:
            for rel, rec in sorted(animated.items()):
                obj = {"aitna_anim": 1, "path": rel, **rec}
                fh.write(json.dumps(obj) + "\n")
        print(f"  dumped reference curves → {dump_path}")

    if not write:
        drift = []
        for rel, rec in animated.items():
            g = load_golden(rel)
            if g is None:
                drift.append(f"{rel}: no committed golden")
                continue
            checks = compare_asset({k: g[k] for k in g if k != "asset" and k != "_"},
                                   rec)
            for kind, msgs in checks.items():
                for _f, m in msgs:
                    drift.append(f"{rel}::{kind}: {m}")
        idx = load_index() or {}
        if only is None:
            if sorted(idx.get("ref_fail", {})) != sorted(ref_fail):
                drift.append(f"ref-fail set moved: {sorted(idx.get('ref_fail', {}))} "
                             f"-> {sorted(ref_fail)}")
            if sorted(idx.get("assets", [])) != sorted(animated):
                drift.append(f"animated-asset set moved: "
                             f"{sorted(idx.get('assets', []))} -> {sorted(animated)}")
        if drift:
            print(f"\n== BAKE DRIFT ({len(drift)}) — the reference no longer "
                  f"reproduces its own goldens ==")
            for d in drift[:60]:
                print(f"  {d}")
            if len(drift) > 60:
                print(f"  [+{len(drift) - 60} more]")
            return 1
        from grammar_freeze import bake_report as BR
        BR.print_verdict((r, load_golden(r), golden_doc(r, animated[r])) for r in animated)
        return 0

    if only is not None:
        print("--only is set: refusing to write goldens from a PARTIAL scan "
              "(use --bake-check or --dump-anim with it)", file=sys.stderr)
        return 2
    for rel, rec in animated.items():
        write_golden(rel, rec)
    import glob
    for stale in glob.glob(os.path.join(GOLDEN_DIR, "*.json")):
        if os.path.basename(stale) == "index.json":
            continue
        if os.path.basename(stale)[:-len(".json")] not in {slug_of(r) for r in animated}:
            os.remove(stale)
            print(f"  pruned orphan golden {os.path.basename(stale)}")
    corpus.write_index(INDEX_PATH, {
        "_": ("Index for grammar_freeze/anim_equiv.py. Regenerate with: "
              "PYTHONPATH=. python3 grammar_freeze/anim_equiv.py --bake-goldens "
              "(no Blender needed — pure Python). `ref_fail` names every corpus "
              "asset the Python reference evaluator could not resolve; "
              "`no_shape` names library modules."),
        "n_phases": N_PHASES,
        "assets": sorted(animated),
        "ref_fail": ref_fail,
        "no_shape": sorted(no_shape),
    })
    print(f"\nwrote {len(animated)} goldens + index → "
          f"{os.path.relpath(GOLDEN_DIR, REPO)}\n"
          f"  COMMIT them, then re-pin the baseline "
          f"(--update-baseline) in the same commit.")
    return 0


# =============================================================== the Rust side ==
def rust_anim(binary: str, root: str) -> tuple[dict, dict, str | None]:
    """({rel: record}, {rel: error}, unavailable_reason). No Rust CLI has an
    `anim` subcommand today (`rust/aitna-cli/src/main.rs` dispatches only
    `compile`/`realize`) — this always reports unavailable unless a future
    binary answers, the same "try it, report why not" shape as
    `mesh_equiv.rust_meshes` / `material_equiv.rust_materials`."""
    import subprocess
    try:
        out = subprocess.run([binary, "anim", "--json", root],
                             capture_output=True, text=True, check=False,
                             timeout=1800)
    except (OSError, subprocess.TimeoutExpired) as ex:
        return {}, {}, f"`aitna anim` did not run: {ex}"
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if out.returncode != 0 and not lines:
        why = (out.stderr.strip().splitlines() or ["no stderr"])[0][:160]
        return {}, {}, f"the Rust CLI has no usable `anim` subcommand yet ({why})"
    return parse_anim_ndjson(lines)


def parse_anim_ndjson(lines) -> tuple[dict, dict, str | None]:
    """The proposed `aitna anim --json` NDJSON contract (module docstring) ->
    ({rel: record}, {rel: error}, unavailable_reason)."""
    recs: dict = {}
    errs: dict = {}
    for ln in lines:
        try:
            env = json.loads(ln)
        except json.JSONDecodeError:
            continue
        rel = env.get("path")
        if rel is None:
            continue
        if "error" in env:
            errs[rel] = str(env["error"])[:160]
            continue
        recs[rel] = {k: v for k, v in env.items() if k not in ("aitna_anim", "path")}
    if not recs and not errs:
        return {}, {}, "`aitna anim --json` emitted nothing"
    return recs, errs, None


# ================================================================== baseline ==
_GATED = (
    ("skip", "down", "SKIP"),
    ("fail", "down", "FAIL"),
    ("ref_fail", "down", "ref-fail (assets)"),
    ("no_shape", "down", "no-shape (lib modules)"),
    ("no_golden", "down", "no-golden (assets)"),
)


def load_baseline() -> dict | None:
    try:
        with open(BASELINE_PATH) as fh:
            return json.load(fh)
    except FileNotFoundError:
        return None


def write_baseline(counts: dict) -> None:
    _write_json(BASELINE_PATH, {
        "_": ("Committed ratchet for grammar_freeze/anim_equiv.py --gate. "
              "Regenerate with: PYTHONPATH=. python3 "
              "grammar_freeze/anim_equiv.py --update-baseline — then COMMIT "
              "the diff. The unit of PASS/SKIP/FAIL is a CHECK (classify / "
              "timebase / curve.<name> / joint.<name> / clip.<name>); "
              "ref-fail and no-golden count ASSETS."),
        "counts": {k: counts[k] for k, _g, _l in _GATED},
        "tolerances": {"tol": TOL, "n_phases": N_PHASES},
    })


def check_baseline(counts: dict, base: dict) -> tuple[list, list]:
    b = base.get("counts", {})
    regressions: list = []
    improvements: list = []
    for key, good, label in _GATED:
        if key not in b:
            continue
        now, was = counts[key], b[key]
        if now == was:
            continue
        worse = now < was if good == "up" else now > was
        (regressions if worse else improvements).append(f"{label}: {was} → {now}")
    live_tol = {"tol": TOL, "n_phases": N_PHASES}
    pinned = base.get("tolerances")
    if pinned is not None and pinned != live_tol:
        regressions.append(
            f"tolerances changed without re-pinning: baseline {pinned} → now "
            f"{live_tol} — re-pin deliberately and say why")
    return regressions, improvements


# ====================================================================== main ==
def _opt(argv: list, name: str) -> str | None:
    return argv[argv.index(name) + 1] if name in argv else None


def main(argv: list) -> int:
    wall_start = time.monotonic()
    verbose = "--verbose" in argv or "-v" in argv
    gate = "--gate" in argv
    update = "--update-baseline" in argv
    if _opt(argv, "--only") and (gate or update):
        print("--only grades a SUBSET, so its counts are not the ratchet's. "
              "Drop --gate/--update-baseline, or drop --only.", file=sys.stderr)
        return 2

    blunt = selftest()
    if blunt:
        print("anim_equiv COMPARATOR SELF-TEST FAILED — the comparator can no "
              "longer see a divergence class it is supposed to catch. Every "
              "count below would be untrustworthy:", file=sys.stderr)
        for b in blunt:
            print(f"  * {b}", file=sys.stderr)
        return 2
    if "--selftest" in argv:
        print("anim_equiv comparator self-test: OK")
        return 0
    only = _opt(argv, "--only")
    if "--bake-goldens" in argv:
        return bake_goldens(True, verbose, only, _opt(argv, "--dump-anim"))
    if "--bake-check" in argv:
        return bake_goldens(False, verbose, only, _opt(argv, "--dump-anim"))

    index = load_index()
    if index is None:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — run "
              f"--bake-goldens (pure Python, no Blender needed)", file=sys.stderr)
        return 2
    rels = [r for r in target_files() if only is None or only in r]
    inscope = set(rels)
    ref_fail = {r: v for r, v in index.get("ref_fail", {}).items() if r in inscope}
    no_shape = {r for r in index.get("no_shape", ()) if r in inscope}
    animated = [r for r in index.get("assets", []) if r in inscope]

    from grammar_freeze import gate_timing, rust_bin as RB
    timing_json = _opt(argv, "--timing-json")
    timing_table = "--timing-table" in argv
    unavailable: str | None = None
    r_recs: dict = {}
    r_errs: dict = {}
    from_file = os.environ.get("AITNA_ANIM_EQUIV_RUST_JSON")
    binary = None if from_file else RB.resolve(RB.DEFAULT_BIN)
    if from_file:
        with open(from_file) as fh:
            r_recs, r_errs, unavailable = parse_anim_ndjson(
                [ln for ln in fh if ln.strip()])
        print(f"candidate anim curves from {from_file} "
              f"(AITNA_ANIM_EQUIV_RUST_JSON), not from the Rust CLI")
    elif binary is None:
        unavailable = ("no Rust binary (set AITNA_RUST_BIN or build "
                       "rust/target/debug/aitna)")
    else:
        try:
            RB.assert_fresh(binary, "anim_equiv", REPO)
        except RB.StaleBinary as ex:
            print(f"anim_equiv REFUSES to run — {ex}", file=sys.stderr)
            return 2
        with corpus.graded_root(animated) as root:
            r_recs, r_errs, unavailable = rust_anim(binary, root)
    # `parse_anim_ndjson` keeps every envelope key but `aitna_anim`/`path`, so
    # the `"ms"` field the CLI now stamps rides along inside each record —
    # pull it out here rather than touch that function's contract.
    ms_out = {rel: rec.pop("ms") for rel, rec in r_recs.items() if "ms" in rec}
    timing = gate_timing.Table(ms_out)

    passes = 0
    skips: list = []
    fails: list = []
    no_golden: list = []
    n_checks = 0
    for rel in animated:
        g = load_golden(rel)
        if g is None:
            no_golden.append(rel)
            continue
        ref = {k: g[k] for k in g if k not in ("asset", "_")}
        cand = r_recs.get(rel)
        with timing.time_compare(rel):
            checks = (compare_asset(ref, cand or {})
                     if (cand is not None and unavailable is None) else None)
            for kind in ("classify", "timebase",
                         *(f"curve.{n}" for n in sorted({*ref["channels"]["joint_keyed"],
                                                         *ref["channels"]["coupled"],
                                                         *ref["channels"]["material"]})),
                         *(f"joint.{n}" for n in sorted(ref["joint_curves"])),
                         *(f"clip.{c['name']}" for c in ref["clips"])):
                n_checks += 1
                key = f"{rel}::{kind}"
                if unavailable is not None:
                    skips.append((key, unavailable))
                    continue
                if cand is None:
                    skips.append((key, r_errs.get(rel, "no rust record for the asset")))
                    continue
                msgs = checks.get(kind, []) if checks is not None else []
                if msgs:
                    fails.append((key, "\n      also: ".join(m for _f, m in msgs) if verbose
                                 else msgs[0][1] + (f"  [+{len(msgs) - 1} more; --verbose]"
                                                    if len(msgs) > 1 else "")))
                else:
                    passes += 1

    if timing_table:
        timing.print_table("anim_equiv")
    if timing_json:
        timing.write_json(timing_json, "anim_equiv", time.monotonic() - wall_start)

    print("=" * 72)
    print("ε ANIMATION DIFFERENTIAL (pure-math tier) — Python reference curves  "
          "vs  `aitna anim`")
    print("=" * 72)
    print(f"corpus assets scanned:             {len(rels)}")
    print(f"assets with `animate`:             {len(animated)}")
    print(f"checks graded:                     {n_checks}")
    print("-" * 72)
    print(f"  PASS      (within tolerance)    {passes}")
    print(f"  SKIP      (no Rust record)      {len(skips)}")
    print(f"  FAIL      (outside tolerance)   {len(fails)}")
    print(f"  ref-fail  (assets)              {len(ref_fail)}")
    print(f"  no-shape  (library modules)     {len(no_shape)}")
    print(f"  no-golden (assets)              {len(no_golden)}")
    print("-" * 72)
    if unavailable:
        print(f"every check SKIPped: {unavailable}")

    if skips and verbose:
        groups: dict = {}
        for k, msg in skips:
            groups.setdefault(msg, []).append(k)
        print(f"\n== SKIP breakdown ({len(skips)} checks, {len(groups)} reasons) ==")
        for reason in sorted(groups, key=lambda r: -len(groups[r])):
            print(f"  {len(groups[reason]):>4}×  {reason}")
            for k in groups[reason][:40]:
                print(f"          {k}")
    if fails:
        print(f"\n== FAIL — outside tolerance ({len(fails)}) ==")
        for k, msg in fails:
            print(f"  {k}\n      {msg}")
    else:
        print("\n== FAIL: ZERO ==")
    if no_golden:
        print(f"\n== no-golden ({len(no_golden)}) — re-run --bake-goldens ==")
        for r in no_golden[:40]:
            print(f"  {r}")
    if ref_fail and verbose:
        print(f"\n== ref-fail ({len(ref_fail)}) — the Python reference could not "
              f"evaluate these ==")
        for r, why in sorted(ref_fail.items()):
            print(f"  {r}: {why}")

    counts = {"pass": passes, "skip": len(skips), "fail": len(fails),
              "ref_fail": len(ref_fail), "no_shape": len(no_shape),
              "no_golden": len(no_golden)}
    if corpus.daily():
        return corpus.daily_verdict("anim", len(fails), corpus.gaps(skips, ref_fail, {}, no_golden))
    if update:
        old = load_baseline()
        if old is not None:
            regressions, _ = check_baseline(counts, old)
            for r in regressions:
                print(f"\n!! pinning a REGRESSION: {r}")
            if regressions:
                print("   That is allowed — but say WHY in the commit message; the "
                      "baseline diff is the review surface.")
        write_baseline(counts)
        print(f"\nwrote baseline → {os.path.relpath(BASELINE_PATH, REPO)}\n"
              f"  COMMIT it with the change that moved the numbers.")
        return 0

    base = load_baseline()
    baseline_bad = False
    if base is None:
        print(f"\n!! no baseline at {os.path.relpath(BASELINE_PATH, REPO)} — run "
              f"with --update-baseline to pin one")
        baseline_bad = gate
    else:
        regressions, improvements = check_baseline(counts, base)
        print("\n" + "-" * 72)
        print("BASELINE RATCHET  (grammar_freeze/anim_equiv_baseline.json)")
        for key, _good, label in _GATED:
            was = base.get("counts", {}).get(key)
            now = counts[key]
            print(f"  {label:<20} baseline {was!s:>5}   now {now:>5}"
                  f"{'' if was == now else '  <== MOVED'}")
        if regressions:
            print("\n  REGRESSION — animation parity got WORSE:")
            for r in regressions:
                print(f"    * {r}")
            print("  Do NOT update the baseline to make this green. Fix the "
                  "check(s) above.")
        if improvements:
            print("\n  IMPROVEMENT — better than the pinned baseline. Ratchet it in:")
            for i in improvements:
                print(f"    * {i}")
            print("    PYTHONPATH=. python3 grammar_freeze/anim_equiv.py "
                  "--update-baseline")
        if not regressions and not improvements:
            print("  unchanged — ratchet holds")
        baseline_bad = bool(regressions or improvements)

    if gate:
        return 1 if baseline_bad else 0
    if unavailable is not None:
        # `--gate` already reddens this case (SKIP moves off the pinned
        # baseline, a REGRESSION). Report mode does not consult the baseline
        # at all, so with every check SKIPped, `fails` is empty and the report
        # would return 0 — "FAIL: ZERO" reading as a clean pass when in fact
        # the comparison never ran (see same_source_equiv's RUST-missing case,
        # RESEARCH.md). Make it loud and give it its own exit code: distinct
        # from 0 (clean, actually compared) and 1 (a real FAIL, actually
        # compared), same convention as same_source_equiv.
        _print_anim_unavailable_banner(unavailable)
        return 2
    return 1 if fails else 0


def _print_anim_unavailable_banner(reason: str) -> None:
    print(f'\n{"#" * 78}', file=sys.stderr)
    print('# THE ANIMATION COMPARISON DID NOT RUN — every check SKIPped.', file=sys.stderr)
    print(f'#   reason: {reason}', file=sys.stderr)
    print('# This is NOT a passing result, no matter how "FAIL: ZERO" reads above.',
          file=sys.stderr)
    print('# Build/point at a Rust binary and re-run. Exit code 2.', file=sys.stderr)
    print(f'{"#" * 78}\n', file=sys.stderr)


def _argv_after_ddash() -> list:
    return sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:]


if __name__ == "__main__":
    raise SystemExit(main(_argv_after_ddash()))
