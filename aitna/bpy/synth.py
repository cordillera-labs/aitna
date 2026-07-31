"""Selector synthesizer — Phase 1 keystone of agent-plans/completed/2026-07-07-face-selection-and-paint.md.

Pure backend, headless, runs inside Blender. Given a built shape and a WORLD-SPACE
hit point on one part, produce a RANKED list of candidate `finish` selectors
(narrowest-first), each with the face set it would paint.

Method = **generate-and-test** (the plan's v1): emit candidate selector TEXT, parse it
to the same target AST `_finish_target` consumes, resolve it FORWARD through the real
matchers (`_finish_target` -> `_select_polys`), and keep only candidates whose face set
contains the hit face. Because we parse the very text we author, the emitted selector
round-trips through the resolver by construction — a synthesized selector cannot be
syntactically or semantically inconsistent with what the realizer will paint.

A face index cannot cross a rebuild (the GLB tags PARTS, not faces), so the input is a
world point: we re-realize the part here and resolve the point to a specific polygon at
synthesis time. The point is the seed; the resolved polygon is the identity. Any emitted
`normal:` is a real face normal (never the client's raw ray) — an off-axis normal like
(1,1,0) matches nothing.
"""
import math

import bpy
import mathutils

from aitna.parse_any import parse  # migration bridge: post-freeze-first, pre-freeze fallback
from aitna import ast as A
from aitna.bpy import geo as G
from aitna.bpy import evaluator as E
from aitna.bpy import realize as R
from aitna.bpy import render as RD
from aitna.bpy import chart as C


# Geo value types that realize to a solid-ish probe worth testing for provenance. A
# non-solid (a bare Path/Surface) simply won't share the hit face — forward-test drops
# it — so the set is permissive; it only prunes obvious non-geometry lets.
_SOLID_GEO = {"Prim", "Xf", "Bevel", "Op", "Weld", "Smin", "Extrude", "Revolve",
              "Sweep", "Shell", "Offset", "Hull", "Loft", "Bridge", "Fracture", "Group"}


def _parse_target(sel_text):
    """The target AST for a selector string, via the real parser — so the node is
    EXACTLY what `_finish_target` expects and the emitted text round-trips."""
    prog = parse(f"__synth = shape {{\n  finish ({sel_text}) with:__m\n}}")
    sd = next(n for n in prog if isinstance(n, A.ShapeDef))
    fin = next(s for s in sd.body if isinstance(s, A.FinishStmt))
    return fin.target


def _vec_text(v):
    """A clean `(x, y, z)` literal (integers stay integers so a snapped axis reads as
    `(0, 0, 1)`, not `(0.0, 0.0, 1.0)`)."""
    def one(x):
        r = round(x, 3)
        return str(int(r)) if r == int(r) else str(r)
    return f"({one(v[0])}, {one(v[1])}, {one(v[2])})"


def _snap_normal(n):
    """Snap a face normal to the nearest cardinal axis when it is within ~10° (so the
    authored selector reads `normal:(0,0,1)`, and matches the host's local face), else
    keep it rounded. Input/return are unit-ish world vectors."""
    v = mathutils.Vector(n)
    if v.length < 1e-9:
        return (0.0, 0.0, 1.0)
    v.normalize()
    COS10 = math.cos(math.radians(10.0))
    for ax in ((1, 0, 0), (0, 1, 0), (0, 0, 1)):
        a = mathutils.Vector(ax)
        d = v.dot(a)
        if d >= COS10:
            return tuple(float(x) for x in ax)
        if d <= -COS10:
            return tuple(-float(x) for x in ax)
    return (v.x, v.y, v.z)


def _resolve_hit(obj, point):
    """(poly_index, world_center, world_normal) of the polygon on `obj` nearest the hit
    point, or None. `obj` is realized with its transform baked in (mesh space == world),
    and `closest_point_on_mesh` returns a real polygon index into `obj.data.polygons`."""
    ok, _loc, _nrm, face_i = obj.closest_point_on_mesh(mathutils.Vector(point))
    if not ok or face_i is None or face_i < 0:
        return None
    p = obj.data.polygons[face_i]
    if p.normal.length < 1e-9:
        return None
    return face_i, tuple(p.center), tuple(p.normal.normalized())


def _poly_tris(obj, idxs):
    """Flat list of world-space triangle vertex coords for polygons `idxs` on `obj`
    (fan-triangulated, 9 floats per tri). `obj` is realized identity-transform so mesh
    coords ARE world coords — the SAME dof-0 space the IDE bakes into its GLB geometry,
    so the client can build an overlay from these directly, with NO face-index mapping
    across the export/triangulation the GLB applies. Rounded to keep the payload small."""
    verts = obj.data.vertices
    out = []
    for i in idxs:
        try:
            loop = obj.data.polygons[i].vertices
        except (IndexError, ReferenceError):
            continue
        if len(loop) < 3:
            continue
        v0 = verts[loop[0]].co
        for k in range(1, len(loop) - 1):
            for co in (v0, verts[loop[k]].co, verts[loop[k + 1]].co):
                out.extend((round(co.x, 5), round(co.y, 5), round(co.z, 5)))
    return out


def _named_operands(sd, env):
    """{name: geo} for every top-level `let` in the shape whose value evaluates to a
    solid-ish geo — the candidate provenance operands `faces from <name>` can read.
    (Pre-named only, per the smallest-slice scope; unnamed inline cutters are the
    isolable-if-named tier, which needs statement insertion / the naming modal.)"""
    out = {}
    for st in sd.body:
        if not isinstance(st, A.LetStmt) or not st.name:
            continue
        try:
            v = env.eval(A.Name(st.line, st.col, id=st.name))
        except Exception:
            continue
        if type(v).__name__ in _SOLID_GEO:
            out[st.name] = v
    return out


# cyl/cone/sphere/prism → the curved-wall selector head that targets it. A prism's
# facets are lateral like a cylinder wall (`cylindrical` selects them).
_LATERAL_HEAD = {"cyl": "cylindrical", "cone": "conical",
                 "sphere": "spherical", "prism": "cylindrical"}


def _facets_flat(obj, idxs, tol_deg=6.0):
    """True when polygons `idxs` are a single FLAT face — their normals cluster tightly
    (within `tol_deg`). A quad or a triangulated flat fan passes; a curved wall's
    facet-cone (planar grabbing a strip of a cylinder) spreads and fails."""
    polys = obj.data.polygons
    ns = [polys[i].normal.normalized() for i in idxs if polys[i].normal.length > 1e-9]
    if not ns:
        return False
    c = math.cos(math.radians(tol_deg))
    return all(n.dot(ns[0]) >= c for n in ns)


def _prim_host(geo):
    """(selector_head, world_axis) when the part peels to a lateral-walled primitive —
    so a click on its curved face gets `cylindrical|conical|spherical on <part> axis:A`
    with the axis from the HOST prim (not the hit facet). Peels transforms + a `shell`
    (a shelled cylinder is still cylindrical). None for anything else (a cube, a boolean —
    where provenance/planar are the right tools). The axis is the prim's local +Z carried
    through the part transform; `spherical` ignores it but a stable value is emitted."""
    base, mat = C._peel_xf(geo)
    if type(base).__name__ == "Shell":
        inner, m2 = C._peel_xf(base.child)
        base, mat = inner, mat @ m2
    if type(base).__name__ != "Prim":
        return None
    head = _LATERAL_HEAD.get(getattr(base, "kind", "") or "")
    if head is None:
        return None
    ax = mathutils.Vector(mat.xform_dir((0.0, 0.0, 1.0), "vector"))
    if ax.length < 1e-9:
        ax = mathutils.Vector((0.0, 0.0, 1.0))
    ax.normalize()
    return head, (ax.x, ax.y, ax.z)


def _span_contains_span(outer, inner):
    """True when source span `outer` (line,col,end_line,end_col) encloses `inner`."""
    if not outer or not inner:
        return False
    return (outer[0], outer[1]) <= (inner[0], inner[1]) and \
           (inner[2], inner[3]) <= (outer[2], outer[3])


def _named_owner(sd, span):
    """The name of the `let` whose RHS TIGHTEST-encloses `span` — so a face stamped
    with a leaf primitive's span resolves to the operand a human named (`let peg =
    cyl … |> move …` owns its inner `cyl`). None when no `let` encloses it (an unnamed
    inline operand → the isolable-if-named case)."""
    best, best_span = None, None
    for st in sd.body:
        if not isinstance(st, A.LetStmt) or st.expr is None:
            continue
        e = st.expr
        es = (e.line, e.col, e.end_line, e.end_col)
        if _span_contains_span(es, span) and (
                best_span is None or _span_contains_span(best_span, es)):
            best, best_span = st.name, es
    return best


def _hit_prov(obj, poly_i, geo, sd):
    """Reverse provenance: the stamped source identity of face `poly_i`. Reads the
    `aitna_prov` id off the face, maps it back to a source span (geo.prov_table), and
    reports whether a `let` NAMES that operand. This is the id-lookup that replaces the
    enumerate-and-test operand walk — O(1), and it reaches operands nested inside
    combinator/`with{}` bodies that standalone re-eval could not reproduce."""
    a = obj.data.attributes.get(R.PROV_ATTR)
    if a is None or a.domain != "FACE" or a.data_type != "INT":
        return None
    pid = a.data[poly_i].value
    if not pid:
        return None
    span = G.prov_table(geo).get(pid)
    if span is None:
        return None
    kind = next((getattr(n, "kind", None) for n in G.walk(geo)
                 if getattr(n, "_prov", None) == span and type(n).__name__ == "Prim"), None)
    idxs = [p.index for p in obj.data.polygons if a.data[p.index].value == pid]
    return {"pid": pid, "span": span, "name": _named_owner(sd, span),
            "suggest": kind or "piece", "faces": len(idxs), "idxs": idxs}


def _part_geo(parts, part_name):
    """The evaluated geo for `part_name` among eval_assembly's (name, geo) pairs — exact
    match first, then the flat/namespaced copy prefix (`bank__0__cap`)."""
    d = dict(parts)
    if part_name in d:
        return d[part_name]
    for n, g in parts:
        if n == part_name or n.startswith(part_name + "__"):
            return g
    return None


def synthesize(sd, params, part_name, point, normal=None, program=None, base_dir=None):
    """Ranked candidate `finish` selectors for a click on `part_name` at world `point`.

    Each candidate is {text, kind, faces, family}: the authorable selector string, its
    class, the number of faces it paints, and whether it is a FAMILY (the shared property
    with no discriminator) or an INSTANCE (one face). Ranked narrowest-first, instance
    before family on ties. Empty list if the part or hit can't be resolved.
    """
    env = E.Env(sd, params, base_dir=base_dir, outer=E._file_scope(program, base_dir))
    parts, _joints, _owner = E.eval_assembly(sd, params, program, base_dir)
    geo = _part_geo(parts, part_name)
    if geo is None:
        return []
    RD.clear_scene()
    obj = R.realize(geo, G.Mat4())
    if obj is None:
        return []
    try:
        hit = _resolve_hit(obj, point)
        if hit is None:
            return []
        poly_i, _hit_c, hit_n = hit
        snapped = _snap_normal(normal if normal is not None else hit_n)

        parts_set = {s.name for s in sd.body if isinstance(s, A.PartStmt)}
        surfaces = {s.name: s.expr for s in sd.body if isinstance(s, A.SurfaceStmt)}
        seen = set()
        cands = []

        def try_candidate(text, kind, family):
            if text in seen:
                return
            seen.add(text)
            try:
                tgt = _parse_target(text)
                desc = E._finish_target(tgt, parts_set, surfaces, env)
            except Exception:
                return
            try:
                if desc[0] == "region" and isinstance(desc[2], dict):
                    idxs = RD._select_polys(obj, desc[2], base_dir)
                elif desc[0] == "side":            # `<part>.front` / `.back`
                    idxs = RD._polys_side(obj, desc[2])
                else:
                    return
            except Exception:
                return
            if poly_i not in idxs:                 # generate-and-TEST: must cover the hit
                return
            # CARDINALITY: `planar` names exactly ONE FLAT face. Reject an emission that
            # resolves to >1 disjoint face (ambiguous — the same rule the B-FINISH-AMBIGUOUS
            # build lint enforces) OR to a curved wall's tessellation facet-cone (a strip of
            # a cylinder — one component, but not one face). A genuine flat face has tightly
            # clustered facet normals; `cylindrical`/provenance is the tool for a wall.
            if kind == "planar" and (
                    RD._face_components(obj, idxs) != 1 or not _facets_flat(obj, idxs)):
                return
            cands.append({"text": text, "kind": kind,
                          "faces": len(idxs), "family": family,
                          "tris": _poly_tris(obj, idxs)})

        # 0) REVERSE PROVENANCE-ID — read the hit face's stamped source directly. The
        #    exact operand, in O(1), including unnamed/nested ones the named-operand loop
        #    below can't see. A NAMED operand routes into the provenance tier; an UNNAMED
        #    inline operand becomes an ISOLABLE-IF-NAMED candidate carrying its source
        #    span, so the UI can `name_operand(span, …)` then re-synthesize `faces from …`.
        #    EXCEPTION — an operand that stamps EVERY face of the part is the part's own
        #    body (`part headlight = cube … |> move …`): the part name already addresses it
        #    (`finish headlight with:…`), so hoisting it to a `let` is a pointless no-op.
        #    Offer isolable only for a PROPER sub-operand (a genuine unnamed inline cutter).
        hp = _hit_prov(obj, poly_i, geo, sd)
        if hp is not None and hp["name"] is None and hp["faces"] < len(obj.data.polygons):
            cands.append({"text": None, "kind": "isolable", "faces": hp["faces"],
                          "family": False, "span": hp["span"], "suggest": hp["suggest"],
                          "tris": _poly_tris(obj, hp["idxs"])})

        # 1) PROVENANCE — the face came from a named operand. Offer the narrowed INSTANCE
        #    (one face) and the un-narrowed FAMILY (all faces that operand contributes).
        #    Prefer the operand the id lookup named (the exact one) so it ranks first.
        named = list(_named_operands(sd, env))
        if hp is not None and hp["name"] in named:
            named.remove(hp["name"]); named.insert(0, hp["name"])
        for name in named:
            try_candidate(f"faces from {name}(normal: {_vec_text(snapped)})",
                          "provenance", False)
            try_candidate(f"faces from {name}", "provenance", True)

        # 2) PLANAR — a flat face of the part, named in its own frame. Forward-tested, so
        #    a transformed part where the world normal ≠ the local one self-rejects (a
        #    peeled-local emission is a later refinement; not needed for the slice).
        try_candidate(f"planar(normal: {_vec_text(snapped)}) on {part_name}",
                      "planar", False)

        # 3) CURVED WALL — a click on a cyl/cone/sphere/prism part's lateral face gets the
        #    native selector, axis from the HOST prim. Forward-tested: a hit on a flat cap
        #    won't match the lateral wall, so it's correctly dropped there.
        host = _prim_host(geo)
        if host is not None:
            head, axis = host
            try_candidate(f"{head}(axis: {_vec_text(_snap_normal(axis))}) on {part_name}",
                          head, True)

        # 4) DOUBLE-SIDED SIDE — a thin slab's broad front/back face. Gated on thinness
        #    (one bbox dim ≪ the others) so it's only offered for actual panels; the real
        #    front/back split is `_polys_side` (forward-tested to cover the hit).
        dims = sorted(float(d) for d in obj.dimensions)
        if dims[2] > 1e-6 and dims[0] < 0.25 * dims[2]:
            try_candidate(f"{part_name}.front", "side", False)
            try_candidate(f"{part_name}.back", "side", False)

        # 5) FACES family by world normal — every coplanar-normal face on the part.
        try_candidate(f"faces({part_name}, normal: {_vec_text(snapped)})",
                      "faces", True)

        # narrowest first; on a tie an instance (¬family) ranks above its family
        cands.sort(key=lambda c: (c["faces"], c["family"]))
        return cands
    finally:
        try:
            bpy.data.objects.remove(obj, do_unlink=True)
        except Exception:
            pass


# ── source write path — the edit.py insertion seam ─────────────────────────────────
# Both authoring moves route through `aitna/edit.py` (span splices + a checker gate),
# so they share ONE insertion implementation and can never emit source the checker
# rejects: `add_finish` writes the picked selector; `name_operand` runs the NAMING PATH
# (hoist an unnamed operand to a `let` so `faces from <name>` becomes authorable).

def add_finish(src, selector_text, material_text, shape_name=None, indent="  "):
    """Return `src` with `finish (<selector_text>) with:<material_text>` appended to the
    named shape's body (last shape when None). Splices around untouched source and passes
    the checker gate. Raises ValueError if the shape is missing or the result won't check.
    (`indent` is accepted for back-compat; the body's own indent is detected.)"""
    from aitna import edit as _edit
    stmt = f"finish ({selector_text}) with:{material_text}"
    new_src, _info = _edit.insert_statement(src, stmt, shape=shape_name)
    return new_src


def name_operand(src, span, name, shape_name=None, ann="Solid"):
    """The isolable-if-named NAMING PATH: hoist the unnamed operand at source `span`
    (a 1-based (line, col, end_line, end_col) AST-node span — e.g. an inline boolean
    cutter) to `let <name>[: <ann>] = …` and rewrite its use to `<name>`, so the
    synthesizer can then author `faces from <name>` against it. Returns the new source;
    raises if the extraction won't check clean."""
    from aitna import edit as _edit
    new_src, _info = _edit.extract_to_let(src, span, name, ann=ann, shape=shape_name)
    return new_src
