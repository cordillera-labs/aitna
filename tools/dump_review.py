"""Geometry-review dump. Runs under Blender:

    blender -b --factory-startup -P tools/dump_review.py -- \\
        . OUT.jsonl standard aitna/eval/programs/*.aitna aitna/gallery/*.aitna

It builds each asset and records EVERY advisory the shipped review pass emits at
the named tier, with its code, its part set, and the joint it names. It changes
no shipped code: the advisories come from `render.geo_review` itself, so a rule
that moves in `render.py` moves here in the same commit.

WHY THIS IS COMMITTED. The geometry review is the last capability the static IDE
cannot reach without Blender (`TODO.md` item 3). Porting a review code to Rust is
a claim that two different kernels read the same solid the same way, and that
claim needs a differential. `grammar_freeze/geo_review_equiv.py` drives this
tool to bake the Blender side into `aitna/golden/geo_review/`, then grades the
Rust `aitna review --json` output against it. An acceptance rule that names an
artifact nobody can rebuild is not an acceptance rule.

The whole-corpus sweep (about 290 files) takes tens of minutes, so the driver
runs it in chunks of assets per Blender process and this tool flushes ONE record
per asset. A hard crash therefore loses only the asset that caused it.

SUPPRESSION IS RECORDED, NOT APPLIED. `geo_review` drops any advisory an
`# aitna-ignore` directive covers. This tool asks for the review with an EMPTY
source text, which suppresses nothing, and then marks each advisory with the
verdict the real source would have given it (`suppressed`). The port has no
suppression scanner yet, so the differential grades the RAW rule; carrying the
flag means the day the scanner lands, the golden already holds the answer.

COLUMNS, per asset:
  parts        — the built MESH objects, by name. The unit every advisory names.
  advisories   — {code, parts, joint, components, suppressed} per advisory,
                 sorted. `components` rides `W-FINISH-AMBIGUOUS` alone: the
                 count of disjoint faces the `planar` selector matched.
  islands      — `_contact_analysis`'s raw loose-part count, and `pieces` its
                 contact-merged chunk count. Both are recorded because the island
                 CAP (600) empties the contact graph on its own, which turns
                 every unrelated part into a `W-FLOAT`. A port that splits
                 islands differently must show it here rather than in a verdict.
  eval_skips   — parts the evaluator dropped. The model is then incomplete, so
                 its advisories describe less than the program denotes.
"""
import functools
import json
import os
import sys
import traceback

argv = sys.argv[sys.argv.index("--") + 1:]
REPO, OUT, TIER = argv[0], argv[1], argv[2]
FILES = argv[3:]
sys.path.insert(0, REPO)

import bpy                                                        # noqa: E402
from aitna.bpy import render as RN                                # noqa: E402
from aitna.bpy import evaluator as E                              # noqa: E402
from aitna.bpy import realize as Rz                               # noqa: E402
from aitna.checker import unsuppressed, unused_rows                            # noqa: E402
from aitna import picks  # noqa: E402
from aitna.parser_postfreeze import parse                         # noqa: E402


# `geo_review_equiv.py` gives both kernels the counts, `N,M`. The shipped rule takes them as
# arguments, and `geo_review` passes none, so the name is rebound here and no shipped code
# changes.
if os.environ.get("AITNA_CLASH_SAMPLES"):
    _path, _box = map(int, os.environ["AITNA_CLASH_SAMPLES"].split(","))
    RN.clash_advisories = functools.partial(RN.clash_advisories, samples=_path, box_samples=_box)

NO_SHAPE = "no top-level shape (a library module)"


def review(path):
    """One asset's record. Raises on a reference failure; the caller charges it."""
    rel = os.path.relpath(os.path.abspath(path), REPO)
    RN.clear_scene()
    # The finish/decal material caches key on `id(mdef)`, and CPython reuses ids
    # across assets — the same one-line clear `mesh_equiv`'s bake worker makes.
    RN._FINISH_MAT_CACHE.clear()
    RN._DECAL_MAT_CACHE.clear()
    src = open(os.path.join(REPO, rel)).read()
    nodes = picks.program(parse(src), os.path.dirname(os.path.join(REPO, rel)))
    RN.PROGRAM = nodes
    RN.BASE_DIR = os.path.dirname(os.path.join(REPO, rel))
    RN.MAIN_SHAPE = os.path.basename(rel)[:-len(".aitna")]
    if not any(n.__class__.__name__ == "ShapeDef" for n in nodes):
        return {"rel": rel, "ok": False, "error": NO_SHAPE}
    sd = RN.main_shape(nodes)
    objs, _rig = RN.build(nodes, {})
    meshes = [o for o in objs if getattr(o, "type", None) == "MESH"]

    RN.NOT_RUN.clear()
    analysis = RN._contact_analysis(meshes)
    # An EMPTY source suppresses nothing, so this is the RAW rule. The real
    # source's verdict rides each advisory as `suppressed` instead.
    advs = RN.geo_review(sd, "", meshes, TIER, analysis=analysis)

    def is_suppressed(a):
        return not unsuppressed([a], src)

    out = []
    for a in advs:
        rec = {"code": a["code"], "parts": sorted(a["parts"]),
               "suppressed": is_suppressed(a)}
        if a.get("joint"):
            rec["joint"] = a["joint"]
        if a.get("pairs") is not None:
            # the pair of a `W-OVERLAP` row with its depth
            rec["pairs"] = [[a1, b1, d] for a1, b1, d in a["pairs"]]
        if a["code"] == "W-CLASH":
            rec["depth"], rec["rest"] = a["depth"], a["rest"]
        if a.get("components") is not None:
            # `W-FINISH-AMBIGUOUS`'s disjoint-face count — the number the port
            # is graded on, beside the advisory itself.
            rec["components"] = a["components"]
        out.append(rec)
    if not E.EVAL_SKIPS and not picks.has_picks(parse(src)):
        ran = {"standard", "animation"} if RN.GEO_TIERS[TIER] >= 2 else {"standard"}
        out += [{"code": a["code"], "parts": [], "suppressed": False}
                for a in unused_rows(advs, src, ran, {n["code"] for n in RN.NOT_RUN})]
    rec = {
        "rel": rel, "ok": True, "shape": sd.name, "tier": TIER,
        "blender": bpy.app.version_string,
        "parts": sorted(o.name for o in meshes),
        "islands": analysis["islands"],
        "pieces": analysis["pieces"],
        "eval_skips": sorted({f"{s}.{p}: {e}" for s, p, e in E.EVAL_SKIPS}),
        "unbuilt": list(Rz.UNBUILT),
    }
    # `W-DETACH` builds the model once for each sample and clears the scene, so it
    # comes after every read of this build.
    if RN.GEO_TIERS[TIER] >= 2:
        out += [{"code": a["code"], "parts": sorted(a["parts"]),
                 "suppressed": is_suppressed(a)}
                for a in RN.detach_advisories(sd, nodes)]
    out.sort(key=lambda r: (r["code"], r["parts"], r.get("joint") or ""))
    rec["advisories"] = out
    rec["not_run"] = list(RN.NOT_RUN)
    return rec


def run():
    with open(OUT, "a") as sink:
        for i, f in enumerate(FILES):
            try:
                rec = review(f)
            except BaseException as ex:                  # noqa: BLE001
                rec = {"rel": os.path.relpath(os.path.abspath(f), REPO),
                       "ok": False,
                       "error": f"{type(ex).__name__}: {str(ex)[:200]}"}
                traceback.print_exc()
            sink.write(json.dumps(rec, sort_keys=True) + "\n")
            sink.flush()
            os.fsync(sink.fileno())
            print(f"[{i+1}/{len(FILES)}] {'OK  ' if rec.get('ok') else 'FAIL'} {f}",
                  flush=True)


run()
