#!/usr/bin/env python3
"""
material_equiv — the ε MATERIAL differential: Blender-baked material VECTORS vs
the Rust realizer's GLB material export.

Sibling of `grammar_freeze/mesh_equiv.py`. That file gates `mesh == denote(ir)`
on the SOLID; this file gates `materials == denote(ir).finishes` on the PER-PART
GLB material contract: the ordered slot NAMES a runtime palette re-binds by, the
per-slot face AREA a multi-primitive glTF split carries, and the scalar PBR field
vector each slot's Principled BSDF (and hence its `pbrMetallicRoughness`) holds.

Same reasons as `mesh_equiv` for METRIC goldens, not meshes/images:

  * The goldens are Blender-baked VECTORS, never renders — so CI and a
    contributor with no Blender/GPU can grade a candidate, and the committed
    artifact stays reviewable in a diff.
  * Pixel-level texture fidelity is a LATER, SEPARATE gate (ratified: an
    image-loss comparator with a high threshold, not byte-exact PNGs). This
    instrument records the texture KIND and its scalar parameters (scale,
    two-tone colors, the `range:` remap), never pixels.

    PYTHONPATH=. python3 grammar_freeze/material_equiv.py                 # the matrix
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --verbose       # + SKIP/FAIL detail
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --gate          # ratchet, CI contract
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --update-baseline
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --selftest      # comparator teeth

    # needs Blender 5.x; writes aitna/golden/material_equiv/
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --bake-goldens
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --bake-goldens --changed
    #   bake ONLY the assets whose input hash moved (grammar_freeze/bake_cache.py)
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --seed-cache
    #   record the current input hashes against the EXISTING goldens — a loud
    #   TRUST operation, see bake_cache.py
    PYTHONPATH=. python3 grammar_freeze/material_equiv.py --bake-check    # re-bake, diff, write nothing
    #   … --only SUBSTR              restrict to matching assets (debugging; never writes goldens)
    #   … --dump-materials FILE      also dump the REFERENCE material vectors in the
    #                                 `aitna materials --json` contract, for the hook below

    # grade a candidate that is not the CLI (a wasm dump, or the reference's own
    # dump — which must come back all-PASS)
    AITNA_MATERIAL_EQUIV_RUST_JSON=<file.ndjson> PYTHONPATH=. \
        python3 grammar_freeze/material_equiv.py --only <asset> --verbose


THE UNIT AND THE VERDICTS
--------------------------
The unit is a PART (one realized mesh object of one asset's entry-point shape),
named `<repo-relpath>::<part>` — the SAME part keys `mesh_equiv` uses, since both
instruments walk the same `render.build()` output. Per part the verdict is one of:

  * PASS     — every gated field is inside tolerance.
  * SKIP     — the Rust side produced no material record for this part. TODAY
               `rust/aitna-wasm/src/realize.rs::build_glb` NEVER READS
               `ir.finishes` (survey S1, confirmed by reading the file in full)
               — it hard-codes one neutral `"aitna_default"` material on every
               primitive. So the committed baseline is ALL-SKIP, deliberately,
               the same starting state `mesh_equiv` began in before the meshing
               code landed. The port's progress is the SKIP count falling.
  * FAIL     — a gated field is outside tolerance. Reported with the field, both
               values, and the tolerance it broke.
  * ref-fail — the Blender REFERENCE could not realize the asset (mirrors
               `mesh_equiv`'s ref-fail set — the SAME assets, since the failure
               is realize-time, upstream of finishes).

`partial` and `no-shape` mirror `mesh_equiv` exactly, same rationale: a
partially-realized asset's material vector describes less than the program
denotes (gated, not silently absorbed); a library module denotes no form.


WHAT THE GOLDEN PINS, PER PART (the by-name contract, survey S1 §2/§4)
------------------------------------------------------------------------
1. `slots`: the ORDERED list of GLB material slot NAMES on the part's mesh, in
   `material_index` order — this is the exact split a Blender-glTF exporter (or
   a Rust writer following survey S1 risk #3) turns into one primitive per name.
   A named Aitna material exports as a same-named slot; an anonymous finish is
   literally `"aitna_finish"` (`build_finish_material`, `render.py:536`); the
   un-finished default is `"aitna_clay"` (`make_material`, `render.py:95`).
   Two uses of ONE named MaterialDef, one `uv:box` and one `uv:chart`, are TWO
   distinct slots (the `(id(MaterialDef), uv_mode)` cache key) — `mesh_equiv`
   has no analogue of this; a Rust port that keys its material cache by
   MaterialDef identity ALONE collapses this case silently.
2. Per slot, `area` (f64, world-space) and `area_fraction` of the part's total
   area — the golden records BOTH, but the GATE grades area DIFFERENTLY by
   part shape (ratified R5, see "THE AREA METRIC" below). NOT face count — a
   different CSG kernel triangulates a face differently by design
   (`mesh_equiv`'s ruling, same reasoning applies here bit for bit); the sum
   of a face's triangle areas is triangulation-invariant, so it is what the
   golden pins.
3. Per slot, the scalar PBR field vector read off the Principled BSDF the
   glTF exporter itself reads: `base_color` RGBA, `metallic`, `roughness`,
   `emission_color`, `emission_strength` (or the literal string `"flow"` when a
   `flow:` travelling-trace graph drives it — glTF core cannot export that
   at all, survey S1 §1), `transmission`, `ior`, `alpha`. A channel driven by a
   TextureDef is recorded as `{"texture": {...}}` instead of a scalar.
4. For a textured/procedural channel: `kind` (`image` | `checker` | `grid` |
   `dots` | `voronoi` | `wave` | `noise` | `gradient` | `missing_texture`),
   `scale` (the node's own Scale input, post `pitch:`/`scale:` resolution —
   NOT the author's `scale:`/`pitch:` value, which this instrument cannot
   recover from the built graph), `colors` (the two-tone base/accent RGB where
   the node graph exposes them directly), and `range` (the `range:` remap,
   when a `MULTIPLY_ADD` VectorMath sits between the pattern and its consumer).
   Never pixels. `missing_texture` is the loud magenta/black "import failed"
   checker (`_missing_checker`, RESEARCH.md: "A failed image import renders
   MAGENTA/black") — detected by its exact scale/color signature, so a
   genuinely broken corpus image is a REVIEWED golden entry, not silently the
   same shape as a real checker pattern.

KNOWN LIMITATION (recorded here, not hidden): a flush DECAL composites a
SECOND Principled BSDF over the host's via a Mix Shader
(`build_decal_material`, `render.py:774`) copying the host's whole node tree —
so the host's ORIGINAL "Principled BSDF"-named node is still present and is
what `_material_raw` below reads (`nt.nodes.get("Principled BSDF")` finds it
first). A decal slot's golden therefore records the HOST material's fields, not
the composited decal — 8 corpus files use `decal` (survey S1 §4); this is a
real gap, not a design choice, and belongs in the consumer slice.


THE JSON CONTRACT FOR THE FUTURE `aitna materials --json` (PROPOSED, unbuilt)
--------------------------------------------------------------------------------
Mirrors `mesh_equiv`'s `aitna realize --json` contract exactly (same NDJSON
framing, same `path`/`error` keys, same "one metric implementation" rule: the
Rust side emits RAW material data, this file computes area fractions and
rounds — never a second, unaudited copy of that arithmetic on the Rust side).

    aitna materials --json <file.aitna>        → ONE JSON object on stdout
    aitna materials --json <dir>                → NDJSON, one object per file

Success:

    {"aitna_materials": 1,
     "path": "aitna/eval/programs/access_panel.aitna",
     "shape": "access_panel",
     "parts": [
       {"name": "backing_plate",
        "slots": [
          {"name": "steel_panel",
           "area": 4.2118,
           "pbr": {
             "base_color": [0.61, 0.62, 0.64, 1.0],
             "metallic": 0.8,
             "roughness": {"texture": {"kind": "noise", "scale": 3.0,
                                        "colors": null, "range": [0.3, 0.6]}},
             "emission_color": null,
             "emission_strength": null,
             "transmission": 0.0,
             "ior": 1.45,
             "alpha": 1.0
           }}
        ]}
     ]}

Asset/part the realizer cannot handle: same `{"error": "..."}` shape as
`aitna realize --json`, at either level.

Rules this contract fixes:

  1. **`area` is WORLD-space, raw (unrounded), summed over the part transform**
     — the same space `mesh_equiv`'s `positions` are in. This file computes
     `area_fraction` from the slot areas it is GIVEN, never trusts a
     Rust-computed fraction — one arithmetic implementation, same rule as
     `mesh_equiv`'s volume/AABB.
  2. **Slot order is `material_index` order**, not alphabetical — it is the
     exporter's primitive order, and a name-set match is not the same claim as
     an ORDER match (a swap is invisible to a set comparison but visible to a
     consuming palette table keyed by primitive index as a fallback).
  3. **A scalar field takes a JSON number; a textured field takes
     `{"texture": {...}}`.** A reader must not guess from array-vs-scalar
     shape alone which channels CAN be textured — `base_color`/`metallic`/
     `roughness`/`normal` can; `transmission`/`ior`/`alpha`/`emission_strength`
     cannot in this pipeline (survey S1 §1's field table) and always appear as
     plain numbers.
  4. **`emission_strength` may be the literal string `"flow"`** instead of a
     number — the ONE field where "cannot represent" is a real answer this
     contract must carry, not paper over with a number that means nothing.
  5. **Exit code 0 even when every asset errored** — same rule as `aitna
     realize --json`.


THE AREA METRIC (ratified R5, 2026-08-06; amended 2026-12-28)
--------------------------------------------------------------
AMENDMENT. The gate also grades the TOTAL area of a part, at 5 % relative. R5
removed area from the grading completely, and golden files that were wrong by 27 %
then stayed in the tree for two months with a green gate. The argument of R5 is
about wobble, and wobble is small: over the whole corpus the largest correct
difference between the two kernels is 2.8 %. A move of more than 5 % is a lost
face, a doubled face or an old golden. The text below is R5 as ratified, and it
stays true for the area of ONE SLOT, which the gate does not grade.

The gate's JOB is `materials == denote(ir).finishes` — the ASSIGNMENT of a
material to a face, not the shape of the mesh underneath it. Absolute `area`
mixes those two questions: a face's world-space area moves with any curved-
surface wobble between the Blender CSG kernel and the Rust one, and that wobble
is FIRST-ORDER on a curved part (a fillet, a bore, a swept rail) because a
small change in vertex position on a curved surface changes the surface's
integral linearly, not quadratically — a curved patch has no flat tangent plane
to absorb a first-order perturbation the way a planar face does. `mesh_equiv`
already owns "does the mesh match" at a tighter tolerance (1e-4 volume/AABB);
grading absolute area again here re-litigates THAT gate's question under a
LOOSER tolerance (1e-3) and blames the wrong slice when it fails.

Of the 113 baseline FAILs before this change, 45 were single-slot parts
failing ONLY on absolute `area` — a lone slot's `area_fraction` is identically
1.0 by construction (`material_metrics`: `frac = area / total`, and `total ==
area` when there is one slot), so a single-slot part's assignment claim is
carried ENTIRELY by its slot NAME and PBR vector. Absolute area added nothing
these 45 parts' NAME/PBR checks did not already cover, and it cost 45 false
FAILs to mesh wobble `mesh_equiv` already grades on its own terms.

The fix: grade by SHAPE, not uniformly.

  * **Single-slot part** (`len(slots) == 1`): grade slot NAME + PBR vector
    only. `area`/`area_fraction` are NOT compared — the fraction is trivially
    1.0 and the absolute area is `mesh_equiv`'s question.
  * **Multi-slot part** (`len(slots) > 1`): grade slot NAME + PBR vector +
    `area_fraction` per slot. Absolute `area` is DROPPED from grading. A
    fraction is a RATIO of two areas computed by the SAME kernel run, so a
    common-mode mesh-wobble term that moves every slot's area by the same
    relative amount cancels in the ratio — what survives in the fraction is
    exactly a face migrating from one slot's assignment to another's, which is
    the mis-assignment this gate exists to catch.

The golden still RECORDS `area` and `total_area` per part (no rebake needed —
`area_fraction` was always derived from them, `material_metrics` below), so a
future instrument that DOES want absolute area has the number without a
re-bake. Only the GATE's comparator (`compare_part`) changed. The amendment above
is that instrument.

THE TOLERANCE TABLE
--------------------
  field              tolerance                    why
  -----------------  ---------------------------  --------------------------------
  slot NAMES          exact, in order              the by-name runtime contract
                                                    (survey S1 §2) — a rename or a
                                                    reorder breaks a palette table.
  slot COUNT          exact                        a missing/extra slot is a
                                                    missing/extra glTF primitive.
  total_area          rel 5e-2, EVERY PART         a gross check: a lost face, a
                                                    doubled face, an old golden.
                                                    See the amendment in "THE AREA
                                                    METRIC" above.
  slot area           NOT GRADED                   `mesh_equiv`'s question, not
                                                    this gate's (ratified R5).
                                                    Still recorded in the golden.
  area_fraction       abs 1e-3, MULTI-SLOT ONLY    a single slot's fraction is
                                                    trivially 1.0 (see "THE AREA
                                                    METRIC" above); on a multi-slot
                                                    part it is the assignment
                                                    signal a common-mode mesh-area
                                                    wobble cancels out of.
  scalar PBR field    abs 1e-4                     an AUTHORED number round-
                                                    tripped through a Blender
                                                    socket's f32 storage (~1.2e-7
                                                    floor) — matches `mesh_equiv`'s
                                                    `aabb` slack rationale (~3
                                                    orders above the floor).
  texture kind        exact                        a kind mismatch is a wrong
                                                    shader family, not a precision
                                                    question.
  texture scale       rel 1e-3                     same class of number as a
                                                    scalar PBR field.
  texture colors       abs 1e-3 per component       ditto.
  texture range        abs 1e-4 per bound           ditto (an authored (lo,hi)).

A metric divergence that is an open design question, not a port bug, is pinned
in `KNOWN_DIVERGENCES` below by exact key, the same discipline `mesh_equiv`
uses — empty today; this instrument has not graded a real Rust candidate yet.


THE RATCHET
-----------
`grammar_freeze/material_equiv_baseline.json` pins the counts, the same
`--gate`/`--update-baseline` discipline as `mesh_equiv`. Today's baseline is
ALL-SKIP — see the module docstring's SKIP verdict above — recorded so the
port's progress (the SKIP count falling as `build_glb` starts reading
`ir.finishes`) is measurable from commit to commit.

A resolved Rust binary must be NEWER than `rust/**` (`rust_bin.assert_fresh`,
imported unmodified from `grammar_freeze/rust_bin.py`); a stale one is refused
with exit 2, for the reason that file documents.
"""
from __future__ import annotations

import json
import math
import os
import subprocess
import sys
import tempfile
import time

# Blender's `--python this_file.py` runs with the repo root NOT yet on
# sys.path (unlike a `python3 -m` / PYTHONPATH=. invocation) — bootstrap it
# before the `grammar_freeze` import below, the same fix `bake_worker` applies
# for the `aitna`/`bpy` imports it needs once running.
_REPO_BOOTSTRAP = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if _REPO_BOOTSTRAP not in sys.path:
    sys.path.insert(0, _REPO_BOOTSTRAP)

# Reused UNMODIFIED from mesh_equiv — pure, generic, no mesh-specific behavior:
# the corpus walk, the golden filename convention, and the JSON writer. Importing
# these does not change mesh_equiv's own behavior or gate (its --selftest and the
# release mesh_equiv_gate twin are untouched by this file).
from grammar_freeze.mesh_equiv import (   # noqa: E402
    REPO, TARGET_GLOBS, corpus, target_files, slug_of, _write_json, _round_sig, ROUND_SIG,
)

GOLDEN_DIR = corpus.golden_dir(os.path.join(REPO, "aitna", "golden", "material_equiv"))
INDEX_PATH = os.path.join(GOLDEN_DIR, "index.json")
BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "material_equiv_baseline.json")

# ------------------------------------------------------------- the tolerances
TOL_AREA_REL = 5.0e-2            # the TOTAL area of a part (R5 as amended on
                                  # 2026-12-28): a gross check, above the
                                  # largest correct kernel difference (2.8 %)
TOL_AREA_FRAC_ABS = 1.0e-3       # multi-slot parts only — see compare_part
TOL_SCALAR_ABS = 1.0e-4
TOL_TEX_SCALE_REL = 1.0e-3
TOL_TEX_COLOR_ABS = 1.0e-3
TOL_TEX_RANGE_ABS = 1.0e-4

# A metric divergence that is an OPEN DESIGN QUESTION rather than a port bug,
# pinned by exact key so it cannot hide inside the FAIL count. Same discipline
# as `mesh_equiv.KNOWN_DIVERGENCES`.
KNOWN_DIVERGENCES: dict[tuple[str, str, str], str] = {}

NO_SHAPE = "no top-level shape to realize (a library module)"


def excused(rel: str, part: str, field: str) -> str | None:
    """No REFERENCE-instability class is known for materials yet (unlike
    `mesh_equiv`'s integer-topology REFERENCE_UNSTABLE) — always None. Kept as
    a function, not deleted, so the comparator call sites read identically to
    `mesh_equiv`'s and a future instability class is a one-line add."""
    return None


# =============================================================== metric core ==
# Pure Python, stdlib only — the SAME split mesh_equiv makes: the Blender worker
# below extracts RAW node-graph/area data, this section turns it into the golden
# record and grades a candidate against it. One arithmetic implementation.

def _round_vec(v, sig: int = ROUND_SIG):
    if v is None:
        return None
    return [_round_sig(float(x), sig) for x in v]


def _round_texinfo(t: dict | None) -> dict | None:
    if t is None:
        return None
    return {
        "kind": t.get("kind"),
        "scale": (_round_sig(float(t["scale"])) if t.get("scale") is not None else None),
        "colors": ([_round_vec(c) for c in t["colors"]] if t.get("colors") else None),
        "range": (_round_vec(t["range"]) if t.get("range") else None),
        "image": t.get("image"),
    }


def _round_channel(v):
    """A scalar PBR channel is either a plain number, a 3/4-vector, the literal
    string `"flow"`, `None`, or `{"texture": {...}}`."""
    if v is None or isinstance(v, str):
        return v
    if isinstance(v, dict) and "texture" in v:
        return {"texture": _round_texinfo(v["texture"])}
    if isinstance(v, (list, tuple)):
        return _round_vec(v)
    return _round_sig(float(v))


def material_metrics(raw: dict) -> dict:
    """The golden record for one part, from the WORKER's raw extraction
    (`_part_material_raw`, Blender-side, below). `raw` = {"slots": [{"name":
    str, "pbr": dict|None}], "areas": [float, ...]}."""
    areas = list(raw.get("areas", []))
    total = sum(areas)
    slots = []
    for i, s in enumerate(raw.get("slots", [])):
        area = areas[i] if i < len(areas) else 0.0
        frac = (area / total) if total > 0.0 else 0.0
        pbr = s.get("pbr")
        rpbr = ({k: _round_channel(v) for k, v in pbr.items()}
                if pbr is not None else None)
        slots.append({"name": s.get("name", ""), "area": _round_sig(area),
                      "area_fraction": _round_sig(frac), "pbr": rpbr})
    return {"slots": slots, "total_area": _round_sig(total)}


# ================================================================ comparator ==
def _cmp_channel(ref, cand, field: str) -> list[tuple[str, str]]:
    """Every mismatch between one PBR channel's ref/cand value. `field` names
    the channel for the message (e.g. `"pbr.base_color"`)."""
    out: list[tuple[str, str]] = []
    r_tex = isinstance(ref, dict) and "texture" in ref
    c_tex = isinstance(cand, dict) and "texture" in cand
    if ref is None and cand is None:
        return out
    if (ref is None) != (cand is None):
        out.append((field, f"{field} ref={ref!r} cand={cand!r}"))
        return out
    if r_tex != c_tex:
        out.append((field, f"{field} texture-ness differs: "
                           f"ref={'texture' if r_tex else ref!r} "
                           f"cand={'texture' if c_tex else cand!r}"))
        return out
    if isinstance(ref, str) or isinstance(cand, str):
        if ref != cand:
            out.append((field, f"{field} ref={ref!r} cand={cand!r}"))
        return out
    if r_tex:
        rt, ct = ref["texture"], cand["texture"]
        if rt.get("kind") != ct.get("kind"):
            out.append((field, f"{field}.kind ref={rt.get('kind')!r} "
                               f"cand={ct.get('kind')!r}"))
        rs, cs = rt.get("scale"), ct.get("scale")
        if rs is not None and cs is not None:
            tol = max(abs(rs) * TOL_TEX_SCALE_REL, 1e-9)
            if abs(cs - rs) > tol:
                out.append((field, f"{field}.scale ref={rs:.6g} cand={cs:.6g}"))
        elif (rs is None) != (cs is None):
            out.append((field, f"{field}.scale ref={rs!r} cand={cs!r}"))
        rc, cc = rt.get("colors"), ct.get("colors")
        if rc is not None and cc is not None and len(rc) == len(cc):
            for k, (ra, ca) in enumerate(zip(rc, cc)):
                for a, b in zip(ra, ca):
                    if abs(a - b) > TOL_TEX_COLOR_ABS:
                        out.append((field, f"{field}.colors[{k}] ref={ra} cand={ca}"))
                        break
        elif (rc is None) != (cc is None):
            out.append((field, f"{field}.colors ref={rc!r} cand={cc!r}"))
        rr, cr = rt.get("range"), ct.get("range")
        if rr is not None and cr is not None:
            for a, b in zip(rr, cr):
                if abs(a - b) > TOL_TEX_RANGE_ABS:
                    out.append((field, f"{field}.range ref={rr} cand={cr}"))
                    break
        elif (rr is None) != (cr is None):
            out.append((field, f"{field}.range ref={rr!r} cand={cr!r}"))
        return out
    # plain scalar or vector
    rv = ref if isinstance(ref, (list, tuple)) else [ref]
    cv = cand if isinstance(cand, (list, tuple)) else [cand]
    if len(rv) != len(cv):
        out.append((field, f"{field} shape differs: ref={ref!r} cand={cand!r}"))
        return out
    for a, b in zip(rv, cv):
        if abs(float(a) - float(b)) > TOL_SCALAR_ABS:
            out.append((field, f"{field} ref={ref!r} cand={cand!r}"))
            break
    return out


def compare_part(ref: dict, cand: dict) -> list[tuple[str, str]]:
    """Every gated divergence between `cand`'s material vector and `ref`'s, as
    (field_key, human_message). Empty list == PASS."""
    out: list[tuple[str, str]] = []
    rslots, cslots = ref["slots"], cand["slots"]
    if len(rslots) != len(cslots):
        out.append(("slot_count",
                    f"slot count ref={len(rslots)} "
                    f"{[s['name'] for s in rslots]!r} "
                    f"cand={len(cslots)} {[s['name'] for s in cslots]!r}"))
        return out          # nothing further is comparable index-for-index
    rnames = [s["name"] for s in rslots]
    cnames = [s["name"] for s in cslots]
    if rnames != cnames:
        out.append(("slot_names", f"slot names/order ref={rnames!r} cand={cnames!r}"))
        return out          # a name/order mismatch makes per-slot comparison meaningless
    # The total area is a GROSS check (R5 as amended, see "THE AREA METRIC" in the
    # module docstring). The bound is far above the wobble between the kernels.
    ra, ca = ref["total_area"], cand["total_area"]
    if abs(ca - ra) > TOL_AREA_REL * max(ra, ca):
        out.append(("total_area",
                    f"total_area ref={ra:.6g} cand={ca:.6g} "
                    f"rel={abs(ca - ra) / max(ra, ca):.3g}"))
    # Ratified R5: the area of one slot is not graded. A single-slot part's
    # fraction is trivially 1.0. A multi-slot part grades the FRACTION: a ratio of
    # two areas from the SAME kernel run cancels a common-mode mesh-wobble term
    # and isolates the assignment signal.
    multi_slot = len(rslots) > 1
    for i, (rs, cs) in enumerate(zip(rslots, cslots)):
        tag = f"[{i}:{rs['name']}]"
        if multi_slot:
            df = abs(cs["area_fraction"] - rs["area_fraction"])
            if df > TOL_AREA_FRAC_ABS:
                out.append(("area_fraction",
                            f"area_fraction {tag} ref={rs['area_fraction']:.6g} "
                            f"cand={cs['area_fraction']:.6g} |Δ|={df:.3g}"))
        rpbr, cpbr = rs.get("pbr"), cs.get("pbr")
        if (rpbr is None) != (cpbr is None):
            out.append(("pbr", f"pbr {tag} ref={rpbr!r} cand={cpbr!r}"))
            continue
        if rpbr is None:
            continue
        for key in sorted(set(rpbr) | set(cpbr)):
            for m, msg in _cmp_channel(rpbr.get(key), cpbr.get(key), f"pbr{tag}.{key}"):
                out.append((m, msg))
    return out


# --------------------------------------------------------- comparator selftest
def _ref_part() -> dict:
    """A synthetic two-slot part with one scalar and one textured channel."""
    return material_metrics({
        "slots": [
            {"name": "steel_panel", "pbr": {
                "base_color": [0.61, 0.62, 0.64, 1.0], "metallic": 0.8,
                "roughness": {"texture": {"kind": "noise", "scale": 3.0,
                                          "colors": None, "range": [0.3, 0.6]}},
                "emission_color": None, "emission_strength": None,
                "transmission": 0.0, "ior": 1.45, "alpha": 1.0}},
            {"name": "aitna_clay", "pbr": {
                "base_color": [0.72, 0.55, 0.40, 1.0], "metallic": 0.0,
                "roughness": 0.5, "emission_color": None,
                "emission_strength": None, "transmission": 0.0, "ior": 1.45,
                "alpha": 1.0}},
        ],
        "areas": [3.0, 1.0],
    })


def _ref_part_single() -> dict:
    """A synthetic ONE-slot part — its `area_fraction` is trivially 1.0, so
    the cases against it (below) prove that the fraction is not graded for a
    single-slot part (ratified R5), while the total area, name and pbr are."""
    return material_metrics({
        "slots": [
            {"name": "steel_panel", "pbr": {
                "base_color": [0.61, 0.62, 0.64, 1.0], "metallic": 0.8,
                "roughness": 0.5, "emission_color": None,
                "emission_strength": None, "transmission": 0.0, "ior": 1.45,
                "alpha": 1.0}},
        ],
        "areas": [4.2],
    })


def selftest() -> list[str]:
    """Non-empty list of failure messages if the comparator lost its teeth. Each
    case perturbs ONE field of a synthetic two-slot part."""
    import copy
    bad: list[str] = []
    ref = _ref_part()

    def case(name: str, cand: dict, want_fail: bool, want_field: str | None = None):
        got = compare_part(ref, cand)
        keys = {k for k, _ in got}
        if bool(got) is not want_fail:
            bad.append(f"{name}: expected {'FAIL' if want_fail else 'PASS'}, "
                       f"got {sorted(keys) if got else 'PASS'}")
        elif want_field and want_field not in keys:
            bad.append(f"{name}: expected field {want_field!r}, got {sorted(keys)}")

    case("identical", copy.deepcopy(ref), False)

    c = copy.deepcopy(ref)
    c["slots"][0]["name"] = "steel_panel_2"
    case("slot renamed", c, True, "slot_names")

    c = copy.deepcopy(ref)
    c["slots"].pop()
    case("slot dropped", c, True, "slot_count")

    # Ratified R5: the area of one slot is NOT graded (mesh_equiv's question).
    # The amendment grades the TOTAL at 5 %: a wobble of 4 % with the fraction held
    # fixed must PASS, and a move of 10 % must fail.
    def scaled(part: dict, k: float) -> dict:
        c = copy.deepcopy(part)
        for s in c["slots"]:
            s["area"] *= k
        c["total_area"] *= k
        return c

    case("all areas moved 4% together (fraction unchanged)", scaled(ref, 1.04), False)
    case("all areas moved 10% together", scaled(ref, 1.1), True, "total_area")
    case("all areas fell 10% together", scaled(ref, 0.9), True, "total_area")
    case("no area at all", scaled(ref, 0.0), True, "total_area")

    # The signal this gate exists for: a face MIS-ASSIGNED from one slot to
    # another moves the FRACTION even though the part's total area is exactly
    # conserved — this must still fail, via area_fraction.
    c = copy.deepcopy(ref)
    moved = 0.5   # a slice of area migrates from slot 0 to slot 1
    c["slots"][0]["area"] -= moved
    c["slots"][1]["area"] += moved
    total = c["slots"][0]["area"] + c["slots"][1]["area"]
    c["slots"][0]["area_fraction"] = c["slots"][0]["area"] / total
    c["slots"][1]["area_fraction"] = c["slots"][1]["area"] / total
    case("face mis-assigned between slots (fraction moves)", c, True,
         "area_fraction")

    c = copy.deepcopy(ref)
    c["slots"][0]["area_fraction"] += 1e-6
    c["slots"][1]["area_fraction"] -= 1e-6
    case("area_fraction moved 1e-6", c, False)

    c = copy.deepcopy(ref)
    c["slots"][0]["pbr"]["metallic"] = 0.5
    case("metallic ref=0.8 cand=0.5", c, True, "pbr[0:steel_panel].metallic")

    c = copy.deepcopy(ref)
    c["slots"][0]["pbr"]["metallic"] = 0.8 + 1e-6
    case("metallic moved 1e-6", c, False)

    c = copy.deepcopy(ref)
    c["slots"][0]["pbr"]["roughness"] = 0.4   # texture -> scalar
    case("roughness texture collapsed to scalar", c, True,
         "pbr[0:steel_panel].roughness")

    c = copy.deepcopy(ref)
    c["slots"][0]["pbr"]["roughness"]["texture"]["kind"] = "checker"
    case("texture kind noise->checker", c, True,
         "pbr[0:steel_panel].roughness")

    c = copy.deepcopy(ref)
    c["slots"][0]["pbr"]["roughness"]["texture"]["scale"] = 3.0 * 1.5
    case("texture scale moved 50%", c, True, "pbr[0:steel_panel].roughness")

    c = copy.deepcopy(ref)
    c["slots"][0]["pbr"]["roughness"]["texture"]["range"] = [0.3, 0.601]
    case("texture range moved 1e-3", c, True, "pbr[0:steel_panel].roughness")

    # Sabotage: a single corrupted golden NUMBER (not a structural change) must
    # fail loudly — this is the exact class the task's --selftest must catch.
    c = copy.deepcopy(ref)
    c["slots"][1]["pbr"]["base_color"][0] = 0.999
    case("corrupted golden base_color[0]", c, True,
         "pbr[1:aitna_clay].base_color")

    # Single-slot part: the fraction is identically 1.0 and is not graded (R5).
    # The total area, the NAME and the PBR are graded.
    ref1 = _ref_part_single()

    def case1(name: str, cand: dict, want_fail: bool, want_field: str | None = None):
        got = compare_part(ref1, cand)
        keys = {k for k, _ in got}
        if bool(got) is not want_fail:
            bad.append(f"{name}: expected {'FAIL' if want_fail else 'PASS'}, "
                       f"got {sorted(keys) if got else 'PASS'}")
        elif want_field and want_field not in keys:
            bad.append(f"{name}: expected field {want_field!r}, got {sorted(keys)}")

    case1("single-slot identical", copy.deepcopy(ref1), False)

    case1("single-slot area moved 3%", scaled(ref1, 1.03), False)
    case1("single-slot area moved 200%", scaled(ref1, 3.0), True, "total_area")

    c = copy.deepcopy(ref1)
    c["slots"][0]["name"] = "steel_panel_2"
    case1("single-slot renamed", c, True, "slot_names")

    c = copy.deepcopy(ref1)
    c["slots"][0]["pbr"]["metallic"] = 0.1
    case1("single-slot metallic ref=0.8 cand=0.1", c, True,
          "pbr[0:steel_panel].metallic")

    # A STALE PIN must redden BOTH exit contracts (`verdict`, below) — aligned
    # with `mesh_equiv.py`'s selftest; see RESEARCH.md's mast_platform genus
    # pin entry for the incident this guards against.
    if verdict(gate=False, baseline_bad=False, stale_pins=[("x", "y", "z")],
               fails=[]) == 0:
        bad.append("verdict(): a stale pin did not fail report mode")
    if verdict(gate=True, baseline_bad=False, stale_pins=[("x", "y", "z")],
               fails=[]) == 0:
        bad.append("verdict(): a stale pin did not fail --gate mode")
    if verdict(gate=False, baseline_bad=False, stale_pins=[], fails=[]) != 0:
        bad.append("verdict(): a clean sweep failed report mode")
    if verdict(gate=True, baseline_bad=False, stale_pins=[], fails=[]) != 0:
        bad.append("verdict(): a clean sweep failed --gate mode")

    return bad


def verdict(gate: bool, baseline_bad: bool, stale_pins: list, fails: list) -> int:
    """The FINAL (non-`unavailable`) exit code `main()` returns, factored out so
    `selftest()` can pin its four corners directly. A STALE PIN — a
    `KNOWN_DIVERGENCES` entry that no longer fires — reddens BOTH the `--gate`
    ratchet and a bare report-mode run: it is not a "movement" question `--gate`
    alone should own, it is a `KNOWN_DIVERGENCES` row that misrepresents a real
    divergence RIGHT NOW. See RESEARCH.md, the mast_platform genus pin entry."""
    if gate:
        return 1 if (baseline_bad or stale_pins) else 0
    return 1 if (fails or stale_pins) else 0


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
        "_": ("Blender-baked MATERIAL VECTOR, NOT a mesh/render. Regenerate with: "
              "PYTHONPATH=. python3 grammar_freeze/material_equiv.py --bake-goldens "
              "(needs Blender 5.x). A moved number is a reviewed claim about what "
              "the reference exporter would emit as GLB material slots."),
        "asset": rel, "shape": rec.get("shape"),
        "eval_skips": rec.get("eval_skips", []),
        "parts": rec["parts"],
    }


def write_golden(rel: str, rec: dict) -> None:
    _write_json(golden_path(rel), golden_doc(rel, rec))


# ============================================================ the Blender bake ==
# Everything below `bake_worker` runs INSIDE Blender and may use bpy freely. The
# driver above it is stdlib-only.

class _NoShape(Exception):
    def __str__(self) -> str:
        return NO_SHAPE


def _texture_info(sock, depth: int = 0) -> dict:
    """Walk BACKWARD from a linked bsdf input socket through the node graph
    render.py built (`_tex_color_socket`/`_tex_scalar_socket`/`_apply_tex_range`/
    `_mix_two_tone`), classifying the pattern and recording its scalar params.
    Best-effort: an unrecognized node keeps walking its first linked input, and
    the fallback records the raw `bl_idname` as the kind rather than guessing."""
    if sock is None or not sock.is_linked or depth > 8:
        return {"kind": "unknown"}
    node = sock.links[0].from_node
    idn = node.bl_idname

    if getattr(node, "label", "").startswith("aitna_tex_"):
        # a composed texture (`render.py::_tex_tree_color_socket`, TEX_TREE_PREFIX):
        # every operation node carries the prefix. No one-leaf summary: the kind
        # `finish.rs::channel` writes for every `TexOp`. It is read BEFORE the
        # MULTIPLY_ADD and MapRange arms, which a `remap` or `smoothstep` node
        # would otherwise match as a leaf's `range:` or as `dots`.
        return {"kind": "tree", "scale": None, "colors": None}
    if idn == "ShaderNodeVectorMath" and getattr(node, "operation", "") == "MULTIPLY_ADD":
        d = list(node.inputs[1].default_value)[0]
        lo = list(node.inputs[2].default_value)[0]
        inner = _texture_info(node.inputs[0], depth + 1)
        inner["range"] = [round(float(lo), 6), round(float(lo + d), 6)]
        return inner
    if idn == "ShaderNodeRGBToBW":
        return _texture_info(node.inputs["Color"], depth + 1)
    if idn == "ShaderNodeMapRange":
        # the `dots` pattern's smoothstep threshold sits between Voronoi.Distance
        # and the two-tone mix — the only MapRange in this graph shape.
        inner = _texture_info(node.inputs["Value"], depth + 1)
        inner["kind"] = "dots"
        return inner
    if idn == "ShaderNodeMix":
        a = next((s for s in node.inputs if s.name == "A" and s.type == "RGBA"), None)
        b = next((s for s in node.inputs if s.name == "B" and s.type == "RGBA"), None)
        fac = node.inputs.get("Factor")
        inner = _texture_info(fac, depth + 1)
        if a is not None and b is not None:
            inner["colors"] = [[round(x, 6) for x in list(a.default_value)[:3]],
                               [round(x, 6) for x in list(b.default_value)[:3]]]
        return inner
    if idn == "ShaderNodeTexImage" and getattr(node, "label", "") == "aitna_bake" \
            and "aitna_texture" in node:
        # a BAKED procedural channel (`aitna/bpy/bake.py`): the image holds
        # Aitna's own field, and the node carries the record of its recipe
        # (`render.py::_tex_record`, the twin of `finish.rs::tex_info`).
        return json.loads(node["aitna_texture"])
    if idn == "ShaderNodeTexImage":
        img = node.image
        path = getattr(img, "filepath_raw", None) or getattr(img, "filepath", None)
        return {"kind": "image",
                "image": (os.path.basename(path) if path
                          else (img.name if img else None)),
                "scale": None, "colors": None}
    if idn == "ShaderNodeTexChecker":
        c1 = list(node.inputs["Color1"].default_value)[:3]
        c2 = list(node.inputs["Color2"].default_value)[:3]
        scale = float(node.inputs["Scale"].default_value)
        missing = (abs(scale - 8.0) < 1e-6
                  and _near(c1, (1.0, 0.0, 1.0)) and _near(c2, (0.03, 0.03, 0.03)))
        return {"kind": "missing_texture" if missing else "checker",
                "scale": scale,
                "colors": [[round(x, 6) for x in c1], [round(x, 6) for x in c2]]}
    if idn == "ShaderNodeTexBrick":
        c1 = list(node.inputs["Color1"].default_value)[:3]
        mortar = list(node.inputs["Mortar"].default_value)[:3]
        return {"kind": "grid", "scale": float(node.inputs["Scale"].default_value),
                "colors": [[round(x, 6) for x in c1], [round(x, 6) for x in mortar]]}
    if idn == "ShaderNodeTexVoronoi":
        return {"kind": "voronoi", "scale": float(node.inputs["Scale"].default_value),
                "colors": None}
    if idn == "ShaderNodeTexWave":
        return {"kind": "wave", "scale": float(node.inputs["Scale"].default_value),
                "colors": None}
    if idn == "ShaderNodeTexNoise":
        return {"kind": "noise", "scale": float(node.inputs["Scale"].default_value),
                "colors": None}
    if idn == "ShaderNodeTexGradient":
        return {"kind": "gradient", "scale": None, "colors": None}
    # unrecognized (mapping/coord/uvmap nodes on the way in): keep walking.
    for inp in node.inputs:
        if inp.is_linked:
            return _texture_info(inp, depth + 1)
    return {"kind": idn}


def _near(a, b, tol: float = 1e-3) -> bool:
    return all(abs(x - y) <= tol for x, y in zip(a, b))


def _material_raw(mat) -> dict:
    """One material's RAW field record, read off the Principled BSDF the same
    way a glTF exporter would (`pbr` is None for a material with no Principled
    node — should not occur for anything `render.py` builds, but recorded
    rather than crashing the whole bake on one asset's authoring bug)."""
    nt = mat.node_tree if mat.use_nodes else None
    bsdf = None
    if nt is not None:
        bsdf = nt.nodes.get("Principled BSDF") or next(
            (n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
    if bsdf is None:
        return {"name": mat.name, "pbr": None}

    def sock(*names):
        for nm in names:
            s = bsdf.inputs.get(nm)
            if s is not None:
                return s
        return None

    def scalar_or_tex(s):
        if s is None:
            return None
        if s.is_linked:
            return {"texture": _texture_info(s)}
        dv = s.default_value
        return list(dv) if hasattr(dv, "__len__") else float(dv)

    bc = sock("Base Color")
    met = sock("Metallic")
    rgh = sock("Roughness")
    em = sock("Emission Color", "Emission")
    es = sock("Emission Strength")
    trn = sock("Transmission Weight", "Transmission")
    ior = sock("IOR")
    alp = sock("Alpha")

    # `_write_bsdf_channels` ONLY touches Emission Color/Strength when
    # `mdef.emission is not None` — so an un-authored material leaves both
    # sockets at Blender's factory default (which is white/nonzero and would
    # otherwise read as a false "authored emission"). The one reliable signal
    # this graph exposes is `flow:` (a distinct node, `aitna_flow`) OR a
    # meaningfully nonzero Emission Strength — gate on those, not on color
    # alone, so an un-authored material reports no emission at all.
    emission_color = None
    emission_strength = None
    is_flow = nt.nodes.get("aitna_flow") is not None
    strength_authored = (es is not None and not es.is_linked
                         and abs(float(es.default_value)) > 1e-9)
    if em is not None and not em.is_linked and (is_flow or strength_authored):
        emission_color = list(em.default_value)[:3]
        emission_strength = "flow" if is_flow else float(es.default_value)

    pbr = {
        "base_color": scalar_or_tex(bc),
        "metallic": scalar_or_tex(met),
        "roughness": scalar_or_tex(rgh),
        "emission_color": emission_color,
        "emission_strength": emission_strength,
        "transmission": float(trn.default_value) if trn is not None else 0.0,
        "ior": float(ior.default_value) if ior is not None else 1.45,
        "alpha": float(alp.default_value) if alp is not None else 1.0,
    }
    return {"name": mat.name, "pbr": pbr}


def _tri_areas_by_slot(ob) -> list[float]:
    """World-space triangle-area sum per `material_index` — triangulation-
    invariant (a face's triangle-area sum equals the face's own area for any
    triangulation of a planar polygon), so a different CSG kernel's split
    cannot move this number. Mirrors `mesh_equiv._world_triangles`'s evaluated-
    mesh path, without needing the positions themselves."""
    import bpy
    dg = bpy.context.evaluated_depsgraph_get()
    oe = ob.evaluated_get(dg)
    me = oe.to_mesh()
    try:
        me.calc_loop_triangles()
        mw = ob.matrix_world
        n_slots = max(len(ob.data.materials), 1)
        areas = [0.0] * n_slots
        for lt in me.loop_triangles:
            a, b, c = (mw @ me.vertices[i].co for i in lt.vertices)
            areas_i = 0.5 * (b - a).cross(c - a).length
            mi = lt.material_index if 0 <= lt.material_index < n_slots else 0
            areas[mi] += areas_i
        return areas
    finally:
        oe.to_mesh_clear()


def _part_material_raw(ob) -> dict:
    mats = list(ob.data.materials)
    slots = [(_material_raw(m) if m is not None else {"name": "", "pbr": None})
             for m in mats]
    areas = _tri_areas_by_slot(ob)
    return {"name": ob.name, "slots": slots, "areas": areas}


def bake_worker(list_path: str, out_path: str, dump_path: str | None = None) -> int:
    """INSIDE BLENDER. Realize each listed asset, extract its material vector
    per mesh part, append to `out_path` as NDJSON — same chunk/flush/dump
    discipline as `mesh_equiv.bake_worker` (its docstring explains the crash-
    recovery contract; unchanged here)."""
    if REPO not in sys.path:
        sys.path.insert(0, REPO)
    import bpy                                     # noqa: F401
    from aitna import picks
    from aitna.parser_postfreeze import parse
    from aitna.bpy import render as Rnd
    from aitna.bpy import evaluator as E
    from aitna.bpy import realize as Rz

    with open(list_path) as fh:
        rels = json.load(fh)
    fh_out = open(out_path, "a")
    fh_dump = open(dump_path, "a") if dump_path else None
    for rel in rels:
        rec: dict = {"rel": rel}
        dump: dict | None = ({"aitna_materials": 1, "path": rel, "parts": []}
                             if fh_dump else None)
        try:
            Rnd.clear_scene()
            Rnd._FINISH_MAT_CACHE.clear()
            Rnd._DECAL_MAT_CACHE.clear()
            src = open(os.path.join(REPO, rel)).read()
            nodes = picks.program(parse(src), os.path.dirname(os.path.join(REPO, rel)))
            Rnd.PROGRAM = nodes
            Rnd.BASE_DIR = os.path.dirname(os.path.join(REPO, rel))
            Rnd.MAIN_SHAPE = os.path.basename(rel)[:-len(".aitna")]
            if not any(n.__class__.__name__ == "ShapeDef" for n in nodes):
                raise _NoShape(rel)
            sd = Rnd.main_shape(nodes)
            objs, _ = Rnd.build(nodes, {})
            parts = {}
            for ob in objs:
                if getattr(ob, "type", None) != "MESH":
                    continue
                raw = _part_material_raw(ob)
                parts[ob.name] = raw
                if dump is not None:
                    dump["parts"].append({
                        "name": ob.name,
                        "slots": [{"name": s["name"], "pbr": s["pbr"]}
                                  for s in raw["slots"]],
                        "areas": raw["areas"]})
            rec["blender"] = bpy.app.version_string
            rec.update(ok=True, shape=sd.name, parts=parts,
                       eval_skips=sorted({f"{s}.{p}: {e}"
                                          for s, p, e in E.EVAL_SKIPS}), unbuilt=list(Rz.UNBUILT))
            if dump is not None:
                dump["shape"] = sd.name
        except _NoShape:
            rec.update(ok=False, error=NO_SHAPE)
            dump = None
        except BaseException as ex:                # noqa: BLE001 — any fault is ref-fail
            rec.update(ok=False, error=f"{type(ex).__name__}: {str(ex)[:200]}")
            dump = None
        fh_out.write(json.dumps(rec, sort_keys=True) + "\n")
        fh_out.flush()
        os.fsync(fh_out.fileno())
        if fh_dump is not None and dump is not None:
            fh_dump.write(json.dumps(dump) + "\n")
            fh_dump.flush()
    fh_out.close()
    if fh_dump is not None:
        fh_dump.close()
    return 0


BLENDER = os.environ.get("BLENDER", "blender")
_ASSET_STALL = 7200.0 if corpus.daily() else 900.0
_POLL = 2.0
_CHUNK = 25          # assets per Blender process — see mesh_equiv.run_bake's rationale


def run_bake(rels: list[str], verbose: bool = False,
             dump_path: str | None = None, on_record=None) -> dict:
    """Drive headless Blender over `rels`, `_CHUNK` assets per process. Returns
    {rel: record}. Structurally identical to `mesh_equiv.run_bake` (same
    chunking/stall/crash-recovery reasoning and the same per-record `on_record`
    stream — see that function's docstring); duplicated rather than imported
    because it dispatches to THIS file's own `--bake-worker` entry point
    (`os.path.abspath(__file__)`)."""
    tmp = tempfile.mkdtemp(prefix="aitna_material_equiv_")
    out_path = os.path.join(tmp, "out.ndjson")
    open(out_path, "w").close()
    done: dict[str, dict] = {}
    offset = 0

    def _drain() -> None:
        nonlocal offset
        with open(out_path) as fh:
            fh.seek(offset)
            data = fh.read()
        end = data.rfind("\n")
        if end < 0:
            return
        for line in data[:end].splitlines():
            line = line.strip()
            if not line:
                continue
            r = json.loads(line)
            if r["rel"] not in done:
                done[r["rel"]] = r
                if on_record is not None:
                    on_record(r)
        offset += end + 1

    pending = list(rels)
    total = len(pending)
    while pending:
        chunk, rest = pending[:_CHUNK], pending[_CHUNK:]
        list_path = os.path.join(tmp, "todo.json")
        with open(list_path, "w") as fh:
            json.dump(chunk, fh)
        cmd = [BLENDER, "--background", "--factory-startup", "--python",
               os.path.abspath(__file__), "--", "--bake-worker", list_path, out_path]
        if dump_path:
            cmd.append(dump_path)
        proc = subprocess.Popen(cmd, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True)
        size, mark = os.path.getsize(out_path), time.monotonic()
        stalled = False
        while proc.poll() is None:
            time.sleep(_POLL)
            now = os.path.getsize(out_path)
            if now != size:
                size, mark = now, time.monotonic()
                _drain()
            elif time.monotonic() - mark > _ASSET_STALL:
                proc.kill()
                stalled = True
                break
        _o, err = proc.communicate()
        tail = ([f"no record for {_ASSET_STALL:.0f}s — killed"] if stalled
                else (err.strip().splitlines()[-1:] if proc.returncode else []))
        _drain()
        remaining = [r for r in chunk if r not in done]
        if remaining:
            victim = remaining[0]
            done[victim] = {"rel": victim, "ok": False,
                            "error": "blender aborted: "
                                     + (tail[0][:160] if tail else "no output")}
            if on_record is not None:
                on_record(done[victim])
            print(f"  ! {victim}: blender aborted "
                  f"({tail[0][:80] if tail else 'no output'})")
            pending = remaining[1:] + rest
        else:
            pending = rest
        print(f"  … {len(done)}/{total} assets", flush=True)
    return done


def bake_goldens(write: bool, verbose: bool, only: str | None = None,
                 dump_path: str | None = None) -> int:
    rels = [r for r in target_files() if only is None or only in r]
    if not rels:
        print(f"no corpus asset matches --only {only!r}", file=sys.stderr)
        return 2
    print(f"baking {len(rels)} assets through Blender ({BLENDER}) …")
    # Hashes come BEFORE the bake — `mesh_equiv.bake_goldens` states why.
    hashes = stamp_hashes(rels) if (write and only is None) else {}
    if dump_path:
        open(dump_path, "w").close()
    recs = run_bake(rels, verbose, dump_path)
    ok = [r for r in rels if recs.get(r, {}).get("ok")]
    bad = {r: recs.get(r, {}).get("error", "no record") for r in rels
           if not recs.get(r, {}).get("ok")}
    no_shape = sorted(r for r, e in bad.items() if e == NO_SHAPE)
    ref_fail = {r: e for r, e in bad.items() if e != NO_SHAPE}
    partial = {r: recs[r]["eval_skips"] for r in ok if recs[r].get("eval_skips")}
    n_parts = sum(len(recs[r]["parts"]) for r in ok)
    print(f"  realized {len(ok)}/{len(rels)} assets, {n_parts} parts; "
          f"ref-fail {len(ref_fail)}; partial {len(partial)}; "
          f"library modules (no shape) {len(no_shape)}")

    golden_recs = {r: {"shape": recs[r]["shape"], "eval_skips": recs[r]["eval_skips"],
                       "parts": {p: material_metrics(raw)
                                for p, raw in recs[r]["parts"].items()}}
                  for r in ok}

    if not write:
        drift = []
        for r in ok:
            g = load_golden(r)
            if g is None:
                drift.append(f"{r}: no committed golden")
                continue
            if g["parts"].keys() != golden_recs[r]["parts"].keys():
                drift.append(f"{r}: part set moved "
                             f"{sorted(g['parts'])} -> {sorted(golden_recs[r]['parts'])}")
                continue
            for p, ref in g["parts"].items():
                for k, msg in compare_part(ref, golden_recs[r]["parts"][p]):
                    if excused(r, p, k) is None:
                        drift.append(f"{r}::{p}: {msg}")
        idx = load_index() or {}
        if only is None and sorted(idx.get("ref_fail", {})) != sorted(ref_fail):
            drift.append(f"ref-fail set moved: {sorted(idx.get('ref_fail', {}))} "
                         f"-> {sorted(ref_fail)}")
        if drift:
            print(f"\n== BAKE DRIFT ({len(drift)}) — the reference no longer "
                  f"reproduces its own goldens ==")
            for d in drift[:60]:
                print(f"  {d}")
            if len(drift) > 60:
                print(f"  [+{len(drift) - 60} more]")
            return 1
        from grammar_freeze import bake_report as BR
        BR.print_verdict((r, load_golden(r), golden_doc(r, golden_recs[r])) for r in ok)
        return 0

    if only is not None:
        print("--only is set: refusing to write goldens from a PARTIAL bake "
              "(use --bake-check or --dump-materials with it)", file=sys.stderr)
        return 2
    for r in ok:
        write_golden(r, golden_recs[r])
    prune_orphan_goldens(set(ok))
    corpus.write_index(INDEX_PATH, index_doc(
        assets=ok, ref_fail=ref_fail, partial=partial, no_shape=no_shape,
        blender=sorted({recs[r].get("blender", "?") for r in ok}),
        input_hash=hashes), baked="all")
    print(f"\nwrote {len(ok)} goldens + index → "
          f"{os.path.relpath(GOLDEN_DIR, REPO)}\n"
          f"  COMMIT them, then re-pin the baseline "
          f"(--update-baseline) in the same commit.")
    return 1 if corpus.unbuilt(recs) else 0


def prune_orphan_goldens(keep: set[str]) -> None:
    """Delete every golden file whose asset is not in `keep` (rels), and
    report each deletion — a dropped golden is a reviewed event."""
    import glob
    slugs = {slug_of(r) for r in corpus.keep_goldens(keep)}
    for stale in glob.glob(os.path.join(GOLDEN_DIR, "*.json")):
        if os.path.basename(stale) == "index.json":
            continue
        if os.path.basename(stale)[:-len(".json")] not in slugs:
            os.remove(stale)
            print(f"  pruned orphan golden {os.path.basename(stale)}")


def index_doc(assets, ref_fail, partial, no_shape, blender, input_hash) -> dict:
    return {
        "_": ("Index for grammar_freeze/material_equiv.py. Regenerate with: "
              "PYTHONPATH=. python3 grammar_freeze/material_equiv.py --bake-goldens "
              "(needs Blender 5.x); re-bake only the moved assets with "
              "--bake-goldens --changed. Same ref_fail/partial/no_shape/"
              "input_hash contract as mesh_equiv's index — see that file's "
              "index docstring and grammar_freeze/bake_cache.py."),
        "blender": blender,
        "assets": sorted(assets),
        "ref_fail": ref_fail,
        "partial": partial,
        "no_shape": sorted(no_shape),
        "input_hash": input_hash,
    }


def stamp_hashes(rels: list[str]) -> dict[str, str]:
    """{rel: input_hash} over `rels`. The stamp adds `mesh_equiv.py`: this
    harness imports its corpus walk AND its `_round_sig`/`ROUND_SIG`, and the
    rounding shapes every committed value."""
    from grammar_freeze import bake_cache as BC
    ver = BC.blender_version(BLENDER)
    st = BC.stamp(BC.realize_files(
        __file__, extra=("grammar_freeze/mesh_equiv.py",)), ver)
    hashes, errs = BC.compute_hashes(rels, st)
    for r, e in sorted(errs.items()):
        print(f"  ! {r}: no input hash ({e[:120]}) — always baked")
    return hashes


def bake_changed(verbose: bool, dump_path: str | None = None, only: str | None = None) -> int:
    """`--bake-goldens --changed` — `mesh_equiv.bake_changed`'s contract, for
    this harness's goldens."""
    from grammar_freeze import bake_cache as BC
    from grammar_freeze.mesh_equiv import apply_outcome, filtered_index
    rels = target_files()
    idx = load_index()
    if idx is None:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — "
              f"run the full --bake-goldens first", file=sys.stderr)
        return 2
    hashes = stamp_hashes(rels)
    old_members = (set(idx.get("assets", [])) | set(idx.get("ref_fail", {}))
                   | set(idx.get("partial", {})) | set(idx.get("no_shape", [])))
    to_bake, removed = BC.plan(rels, hashes, idx.get("input_hash", {}))
    if only is not None:        # one row file for each program, so the rest of the tree stays as it is
        to_bake = [r for r in to_bake if only in r]
        hashes = {**idx.get("input_hash", {}), **{r: hashes[r] for r in to_bake if r in hashes}}
    removed = sorted(set(removed) | (old_members - set(rels)))
    print(f"--changed: {len(rels)} assets enumerated, {len(to_bake)} to bake, "
          f"{len(removed)} index entries to drop")
    for r in removed:
        print(f"  - dropped (no longer in the corpus): {r}")

    doc = filtered_index(idx, rels)
    recs: dict[str, dict] = {}

    def on_record(rec: dict) -> None:
        rel = rec["rel"]
        recs[rel] = rec
        if rec.get("ok"):
            write_golden(rel, {
                "shape": rec["shape"], "eval_skips": rec["eval_skips"],
                "parts": {p: material_metrics(raw)
                          for p, raw in rec["parts"].items()}})
        apply_outcome(doc, rel, rec)
        if rel in hashes:
            doc["input_hash"][rel] = hashes[rel]
        corpus.write_index(INDEX_PATH, index_doc(**doc))

    if to_bake:
        if dump_path:
            open(dump_path, "w").close()
        print(f"baking {len(to_bake)} assets through Blender ({BLENDER}) …")
        run_bake(to_bake, verbose, dump_path, on_record=on_record)

    final = filtered_index(idx, rels)
    for rel, rec in recs.items():
        if rel in set(rels):
            apply_outcome(final, rel, rec)
    final["input_hash"] = {r: hashes[r] for r in rels if r in hashes}
    prune_orphan_goldens(set(final["assets"]))
    corpus.write_index(INDEX_PATH, index_doc(**final))
    n_ok = sum(1 for r in to_bake if recs.get(r, {}).get("ok"))
    print(f"\n--changed: baked {len(to_bake)} assets ({n_ok} ok), dropped "
          f"{len(removed)} index entries; index rebuilt over {len(rels)} "
          f"assets → {os.path.relpath(INDEX_PATH, REPO)}")
    if to_bake:
        print("  COMMIT the moved goldens + index, then re-pin the baseline "
              "(--update-baseline) in the same commit.")
    return 1 if corpus.unbuilt(recs) else 0


def seed_cache() -> int:
    """`--seed-cache` — `mesh_equiv.seed_cache`'s TRUST contract, for this
    harness's goldens."""
    from grammar_freeze.mesh_equiv import filtered_index
    rels = target_files()
    idx = load_index()
    if idx is None:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — "
              f"nothing to seed; run the full --bake-goldens", file=sys.stderr)
        return 2
    ref_fail = idx.get("ref_fail", {})
    no_shape = set(idx.get("no_shape", []))
    unaccounted = [r for r in rels
                   if load_golden(r) is None
                   and r not in ref_fail and r not in no_shape]
    if unaccounted:
        print(f"--seed-cache REFUSES: {len(unaccounted)} enumerated assets "
              f"have no golden file and no failure row — bake them first:",
              file=sys.stderr)
        for r in unaccounted[:20]:
            print(f"  {r}", file=sys.stderr)
        return 2
    final = filtered_index(idx, rels)
    keep = set(rels)
    final["assets"] = sorted(r for r in rels
                             if r not in ref_fail and r not in no_shape)
    dropped = sorted((set(idx.get("assets", [])) | set(ref_fail)
                      | set(idx.get("partial", {}))
                      | set(idx.get("no_shape", []))) - keep)
    final["input_hash"] = stamp_hashes(rels)
    corpus.write_index(INDEX_PATH, index_doc(**final), baked="none")
    print(f"\n== SEED-CACHE (a TRUST operation) ==\n"
          f"  Recorded {len(final['input_hash'])} input hashes against the "
          f"EXISTING goldens in {os.path.relpath(GOLDEN_DIR, REPO)} WITHOUT "
          f"baking.\n"
          f"  This asserts: the goldens on disk come from a fully green bake "
          f"of exactly the current sources.\n"
          f"  assets {len(final['assets'])}; ref_fail {len(final['ref_fail'])}; "
          f"partial {len(final['partial'])}; no_shape {len(final['no_shape'])}; "
          f"dropped stale rows: {dropped if dropped else 'none'}")
    return 0


# =============================================================== the Rust side ==
def rust_materials(binary: str, root: str,
                   ms_out: dict[str, float] | None = None) -> tuple[dict, dict, str | None]:
    """({rel: {part: dict|str}}, {rel: error}, unavailable_reason). No Rust CLI
    has a `materials` subcommand today (survey S1: `build_glb` never reads
    `ir.finishes`), so this ALWAYS returns an unavailable reason unless the
    binary happens to answer one — the same "try it, report why not" shape as
    `mesh_equiv.rust_meshes`, kept parallel for when the subcommand lands.

    `ms_out`, when given, is filled with {rel: ms} — see `mesh_equiv.rust_meshes`."""
    try:
        out = subprocess.run([binary, "materials", "--json", root],
                             capture_output=True, text=True, check=False,
                             timeout=1800)
    except (OSError, subprocess.TimeoutExpired) as ex:
        return {}, {}, f"`aitna materials` did not run: {ex}"
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if out.returncode != 0 and not lines:
        why = (out.stderr.strip().splitlines() or ["no stderr"])[0][:160]
        return {}, {}, f"the Rust CLI has no usable `materials` subcommand yet ({why})"
    return parse_materials_ndjson(lines, ms_out)


def parse_materials_ndjson(lines,
                           ms_out: dict[str, float] | None = None) -> tuple[dict, dict, str | None]:
    """The proposed `aitna materials --json` NDJSON contract (module docstring)
    → ({rel: {part: golden-shaped dict | error str}}, {rel: error},
    unavailable_reason)."""
    parts_by_asset: dict = {}
    errs: dict = {}
    for ln in lines:
        try:
            env = json.loads(ln)
        except json.JSONDecodeError:
            continue
        rel = env.get("path")
        if rel is None:
            continue
        if ms_out is not None and isinstance(env.get("ms"), (int, float)):
            ms_out[rel] = float(env["ms"])
        if "error" in env:
            errs[rel] = str(env["error"])[:160]
            continue
        parts: dict = {}
        for p in env.get("parts", ()):
            nm = p.get("name")
            if nm is None:
                continue
            if "error" in p:
                parts[nm] = str(p["error"])[:160]
                continue
            raw = {"slots": p.get("slots", []), "areas": p.get("areas", [])}
            # a direct-contract dump may already give areas per slot inside
            # each slot dict (`{"name","area","pbr"}`) rather than a parallel
            # `areas` list — accept both shapes.
            if not raw["areas"] and raw["slots"] and "area" in raw["slots"][0]:
                raw["areas"] = [s.get("area", 0.0) for s in raw["slots"]]
            parts[nm] = material_metrics(raw)
        parts_by_asset[rel] = parts
    if not parts_by_asset and not errs:
        return {}, {}, "`aitna materials --json` emitted nothing"
    return parts_by_asset, errs, None


# ================================================================== baseline ==
_GATED = (
    ("skip", "down", "SKIP"),
    ("fail", "down", "FAIL"),
    ("ref_fail", "down", "ref-fail (assets)"),
    ("partial", "down", "partial (assets)"),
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
        "_": ("Committed ratchet for grammar_freeze/material_equiv.py --gate. "
              "Regenerate with: PYTHONPATH=. python3 "
              "grammar_freeze/material_equiv.py --update-baseline   — then COMMIT "
              "the diff. The unit of PASS/SKIP/FAIL is a PART; ref-fail, partial "
              "and no-golden count ASSETS."),
        "counts": {k: counts[k] for k, _g, _l in _GATED},
        "tolerances": {"area_rel": TOL_AREA_REL, "area_frac_abs": TOL_AREA_FRAC_ABS,
                       "scalar_abs": TOL_SCALAR_ABS, "tex_scale_rel": TOL_TEX_SCALE_REL,
                       "tex_color_abs": TOL_TEX_COLOR_ABS,
                       "tex_range_abs": TOL_TEX_RANGE_ABS},
    })


def check_baseline(counts: dict, base: dict) -> tuple[list[str], list[str]]:
    b = base.get("counts", {})
    regressions: list[str] = []
    improvements: list[str] = []
    for key, good, label in _GATED:
        if key not in b:
            continue
        now, was = counts[key], b[key]
        if now == was:
            continue
        worse = now < was if good == "up" else now > was
        (regressions if worse else improvements).append(f"{label}: {was} → {now}")
    live_tol = {"area_rel": TOL_AREA_REL, "area_frac_abs": TOL_AREA_FRAC_ABS,
               "scalar_abs": TOL_SCALAR_ABS, "tex_scale_rel": TOL_TEX_SCALE_REL,
               "tex_color_abs": TOL_TEX_COLOR_ABS, "tex_range_abs": TOL_TEX_RANGE_ABS}
    pinned = base.get("tolerances")
    if pinned is not None and pinned != live_tol:
        regressions.append(
            f"tolerances changed without re-pinning: baseline {pinned} → now "
            f"{live_tol} — re-pin deliberately and say why")
    return regressions, improvements


# ====================================================================== main ==
def _opt(argv: list[str], name: str) -> str | None:
    return argv[argv.index(name) + 1] if name in argv else None


def main(argv: list[str]) -> int:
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
        print("material_equiv COMPARATOR SELF-TEST FAILED — the comparator can "
              "no longer see a divergence class it is supposed to catch. Every "
              "count below would be untrustworthy:", file=sys.stderr)
        for b in blunt:
            print(f"  * {b}", file=sys.stderr)
        return 2
    if "--selftest" in argv:
        from grammar_freeze import bake_cache as BC
        blunt = BC.selftest()
        if blunt:
            print("material_equiv BAKE-CACHE SELF-TEST FAILED:", file=sys.stderr)
            for b in blunt:
                print(f"  * {b}", file=sys.stderr)
            return 2
        print("material_equiv comparator + bake-cache self-test: OK")
        return 0
    only = _opt(argv, "--only")
    if "--seed-cache" in argv:
        return seed_cache()
    if "--bake-goldens" in argv:
        if "--changed" in argv:
            return bake_changed(verbose, _opt(argv, "--dump-materials"), only)
        return bake_goldens(True, verbose, only, _opt(argv, "--dump-materials"))
    if "--bake-check" in argv:
        return bake_goldens(False, verbose, only, _opt(argv, "--dump-materials"))

    rels = [r for r in target_files() if only is None or only in r]
    index = load_index()
    if index is None:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — run "
              f"--bake-goldens (needs Blender 5.x)", file=sys.stderr)
        return 2
    inscope = set(rels)
    ref_fail = {r: v for r, v in index.get("ref_fail", {}).items() if r in inscope}
    partial = {r: v for r, v in index.get("partial", {}).items() if r in inscope}
    no_shape = {r for r in index.get("no_shape", ()) if r in inscope}

    from grammar_freeze import gate_timing, rust_bin as RB
    timing_json = _opt(argv, "--timing-json")
    timing_table = "--timing-table" in argv
    ms_out: dict[str, float] = {}
    unavailable: str | None = None
    r_parts: dict = {}
    r_errs: dict = {}
    from_file = os.environ.get("AITNA_MATERIAL_EQUIV_RUST_JSON")
    binary = None if from_file else RB.resolve(RB.DEFAULT_BIN)
    if from_file:
        with open(from_file) as fh:
            r_parts, r_errs, unavailable = parse_materials_ndjson(
                [ln for ln in fh if ln.strip()], ms_out)
        print(f"candidate materials from {from_file} "
              f"(AITNA_MATERIAL_EQUIV_RUST_JSON), not from the Rust CLI")
    elif binary is None:
        unavailable = ("no Rust binary (set AITNA_RUST_BIN or build "
                       "rust/target/debug/aitna)")
    else:
        try:
            RB.assert_fresh(binary, "material_equiv", REPO)
        except RB.StaleBinary as ex:
            print(f"material_equiv REFUSES to run — {ex}", file=sys.stderr)
            return 2
        with corpus.graded_root(rels) as root:
            r_parts, r_errs, unavailable = rust_materials(binary, root, ms_out)
    timing = gate_timing.Table(ms_out)

    passes = 0
    skips: list[tuple[str, str]] = []
    fails: list[tuple[str, str]] = []
    no_golden: list[str] = []
    n_parts = 0
    known_hits: set[tuple[str, str, str]] = set()
    for rel in rels:
        if rel in ref_fail or rel in no_shape:
            continue
        g = load_golden(rel)
        if g is None:
            no_golden.append(rel)
            continue
        rparts = r_parts.get(rel)
        with timing.time_compare(rel):
            for part, ref in sorted(g["parts"].items()):
                n_parts += 1
                key = f"{rel}::{part}"
                if unavailable is not None:
                    skips.append((key, unavailable))
                    continue
                if rparts is None:
                    skips.append((key, r_errs.get(rel, "no rust record for the asset")))
                    continue
                cand = rparts.get(part)
                if cand is None:
                    skips.append((key, "the Rust exporter produced no such part"))
                    continue
                if isinstance(cand, str):
                    skips.append((key, cand))
                    continue
                bad = []
                for field, msg in compare_part(ref, cand):
                    if excused(rel, part, field) is not None:
                        continue
                    why = KNOWN_DIVERGENCES.get((rel, part, field))
                    if why is not None:
                        known_hits.add((rel, part, field))
                        continue
                    bad.append(msg)
                if bad:
                    fails.append((key, "\n      also: ".join(bad) if verbose else
                                  bad[0] + (f"  [+{len(bad) - 1} more; --verbose]"
                                            if len(bad) > 1 else "")))
                else:
                    passes += 1

    lost, built_now = corpus.not_in_reference({r: (load_golden(r)["parts"], r_parts[r]) for r in rels if r in r_parts
                                               and r not in ref_fail and r not in no_shape and r not in no_golden})
    fails += [] if corpus.daily() else lost

    if timing_table:
        timing.print_table("material_equiv")
    if timing_json:
        timing.write_json(timing_json, "material_equiv", time.monotonic() - wall_start)

    print("=" * 72)
    print("ε MATERIAL DIFFERENTIAL — Blender-baked material vectors  vs  "
          "`aitna materials`")
    print("=" * 72)
    print(f"corpus assets:                    {len(rels)}")
    print(f"assets with goldens:              "
          f"{len(rels) - len(ref_fail) - len(no_shape) - len(no_golden)}")
    print(f"parts graded:                     {n_parts}")
    print("-" * 72)
    print(f"  PASS      (within tolerance)    {passes}")
    print(f"  SKIP      (no Rust material)    {len(skips)}")
    print(f"  FAIL      (outside tolerance)   {len(fails)}")
    print(f"  ref-fail  (assets)              {len(ref_fail)}")
    print(f"  partial   (assets)              {len(partial)}")
    print(f"  no-shape  (library modules)     {len(no_shape)}")
    print(f"  no-golden (assets)              {len(no_golden)}")
    print("-" * 72)
    if unavailable:
        print(f"every part SKIPped: {unavailable}")

    if skips and verbose:
        groups: dict[str, list[str]] = {}
        for k, msg in skips:
            groups.setdefault(msg, []).append(k)
        print(f"\n== SKIP breakdown ({len(skips)} parts, {len(groups)} reasons) ==")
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
        print(f"\n== ref-fail ({len(ref_fail)}) — the Blender reference could not "
              f"realize these ==")
        for r, why in sorted(ref_fail.items()):
            print(f"  {r}: {why}")
    if partial and verbose:
        print(f"\n== partial ({len(partial)}) — realized with parts DROPPED at eval ==")
        for r, why in sorted(partial.items()):
            print(f"  {r}: {'; '.join(why)[:160]}")

    stale_pins = sorted(corpus.in_scope(KNOWN_DIVERGENCES, rels) - known_hits)
    if KNOWN_DIVERGENCES:
        print(f"\n== KNOWN DIVERGENCE — real, pinned, UNDECIDED "
              f"({len(known_hits)}/{len(KNOWN_DIVERGENCES)} still observed) ==")
        for (rel, part, field), why in sorted((k, KNOWN_DIVERGENCES[k]) for k in corpus.in_scope(KNOWN_DIVERGENCES, rels)):
            mark = ("observed" if (rel, part, field) in known_hits
                    else "NOT OBSERVED (stale pin)")
            print(f"  [{mark}] {rel}::{part} {field}\n      {why}")

    counts = {"pass": passes, "skip": len(skips), "fail": len(fails),
              "ref_fail": len(ref_fail), "partial": len(partial),
              "no_shape": len(no_shape), "no_golden": len(no_golden)}
    if corpus.daily():
        old = corpus.old_reference(INDEX_PATH, stamp_hashes(rels))
        return corpus.daily_verdict("material", len(fails), corpus.gaps(skips + lost, ref_fail, partial, no_golden) + old,
                                    len(stale_pins))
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
        print("BASELINE RATCHET  (grammar_freeze/material_equiv_baseline.json)")
        for key, _good, label in _GATED:
            was = base.get("counts", {}).get(key)
            now = counts[key]
            print(f"  {label:<20} baseline {was!s:>5}   now {now:>5}"
                  f"{'' if was == now else '  <== MOVED'}")
        if regressions:
            print("\n  REGRESSION — material parity got WORSE:")
            for r in regressions:
                print(f"    * {r}")
            print("  Do NOT update the baseline to make this green. Fix the "
                  "part(s) above.")
        if improvements:
            print("\n  IMPROVEMENT — better than the pinned baseline. Ratchet it in:")
            for i in improvements:
                print(f"    * {i}")
            print("    PYTHONPATH=. python3 grammar_freeze/material_equiv.py "
                  "--update-baseline")
        if not regressions and not improvements:
            print("  unchanged — ratchet holds")
        baseline_bad = bool(regressions or improvements)

    for k in built_now:
        print(f"\n  STALE: the reference builds {k} now. Take it out of grammar_freeze/reference_gaps.json")
    if stale_pins:
        print("\n  STALE PIN — a KNOWN_DIVERGENCES entry no longer fires; delete "
              "it from grammar_freeze/material_equiv.py:")
        for rel, part, field in stale_pins:
            print(f"    * {rel}::{part} {field}")
    stale_pins += built_now

    # A STALE PIN reddens BOTH the report and `--gate` exit contracts (aligned
    # with `mesh_equiv.py` — see its comment at the equivalent site, and
    # RESEARCH.md's mast_platform genus pin entry): a `KNOWN_DIVERGENCES` row
    # that no longer fires lies about a real divergence right now, which is not
    # a "movement" question `--gate` alone should own. `verdict()` (above, in
    # `selftest()`'s neighbourhood) is unit-tested by `selftest()`, which runs
    # unconditionally at the top of this function.
    if gate:
        return verdict(gate, baseline_bad, stale_pins, fails)
    if unavailable is not None:
        # `--gate` already reddens this case (SKIP moves off the pinned
        # baseline, a REGRESSION). Report mode does not consult the baseline
        # at all, so with every part SKIPped, `fails` is empty and the report
        # would return 0 — "FAIL: ZERO" reading as a clean pass when in fact
        # the comparison never ran (see same_source_equiv's RUST-missing case,
        # RESEARCH.md). Make it loud and give it its own exit code: distinct
        # from 0 (clean, actually compared) and 1 (a real FAIL, actually
        # compared), same convention as same_source_equiv.
        _print_material_unavailable_banner(unavailable)
        return 2
    return verdict(gate, baseline_bad, stale_pins, fails)


def _print_material_unavailable_banner(reason: str) -> None:
    print(f'\n{"#" * 78}', file=sys.stderr)
    print('# THE MATERIAL COMPARISON DID NOT RUN — every part SKIPped.', file=sys.stderr)
    print(f'#   reason: {reason}', file=sys.stderr)
    print('# This is NOT a passing result, no matter how "FAIL: ZERO" reads above.',
          file=sys.stderr)
    print('# Build/point at a Rust binary and re-run. Exit code 2.', file=sys.stderr)
    print(f'{"#" * 78}\n', file=sys.stderr)


def _argv_after_ddash() -> list[str]:
    return sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:]


if __name__ == "__main__":
    _args = _argv_after_ddash()
    if _args and _args[0] == "--bake-worker":
        raise SystemExit(bake_worker(_args[1], _args[2],
                                     _args[3] if len(_args) > 3 else None))
    raise SystemExit(main(_args))
